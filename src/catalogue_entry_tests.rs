use super::*;
use crate::catalogue::{Availability, Credit, LabelRef, Release, Why};
use crate::catalogue_panel::tests::{Fake, hit, screen};
use std::time::{Duration, Instant};

pub(crate) fn program(id: i64, name: &str, fetchable: bool) -> Download {
    Download { id, entry: 3012, kind: FileKind::Tape, kind_text: "Tape image".into(), name: name.into(), fetchable, refused: (!fetchable).then(|| "Its owner doesn't allow it to be given away.".to_string()), ..screen(id) }
}

pub(crate) fn entry(source: &'static str, id: i64, title: &str, status: Status, downloads: Vec<Download>) -> Entry {
    Entry {
        source,
        id,
        title: title.into(),
        machine: Some("ZX-Spectrum 48K".into()),
        machines: vec!["spectrum48"],
        year: Some(1983),
        genre: Some("Arcade Game: Platform".into()),
        players: Some(1),
        language: Some("English".into()),
        availability: Availability { status, text: if status == Status::Denied { "Distribution denied - still for sale".into() } else { "Available".into() } },
        authors: vec![Credit { label: LabelRef { id: 7, name: "Matthew Smith".into() }, team: None, roles: vec!["Code".into()] }],
        releases: vec![Release { number: 0, year: Some(1983), month: None, day: None, publishers: vec![LabelRef { id: 8, name: "Bug-Byte".into() }], price: Some("\u{A3}5.95".into()) }],
        aliases: Vec::new(),
        downloads,
        references: Vec::new(),
        relations: Vec::new(),
        remakes: Vec::new(),
        notes: Vec::new(),
    }
}

fn reference(kind: &str, type_in: bool, page: u32) -> Reference {
    Reference { kind: kind.into(), type_in, magazine_id: 1, magazine: "Sinclair User".into(), issue_id: 2, issue: "7".into(), year: Some(1983), month: Some(10), page, page_url: Some("https://example.invalid/su/7/page-012.jpg".into()), issue_pdf: Some("https://example.invalid/su/Issue 7.pdf".into()), original: true }
}

fn wait(page: &mut EntryPage) -> Option<Fetched> {
    for _ in 0..400 {
        if let Some(done) = page.tick() {
            return Some(done);
        }
        if page.fetching.is_none() && !matches!(page.content, Content::Loading) {
            return None;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("it never finished");
}

#[test]
fn a_denied_entrys_programs_offer_nothing_but_its_screens_still_do() {
    let denied = entry("fake", 3012, "Manic Miner", Status::Denied, vec![program(1, "ManicMiner.tap.zip", false), screen(2)]);
    let offers = offers(&denied);
    assert_eq!(offers.len(), 2);
    assert!(!offers[0].open && !offers[0].run && !offers[0].send, "nothing to fetch");
    assert_eq!(offers[0].why_not.as_deref(), Some("Its owner doesn't allow it to be given away."));
    assert!(offers[1].open && !offers[1].run && !offers[1].send && offers[1].why_not.is_none(), "a screen opens, but isn't run or sent");
    assert_eq!(denied_words(&denied).unwrap(), "Distribution denied - still for sale: its owner doesn't allow its programs to be given away, so none is offered here.");
    let free = entry("fake", 1, "Jetpac", Status::Available, vec![program(3, "Jetpac.tap", true)]);
    assert!(denied_words(&free).is_none());
    let offers = super::offers(&free);
    assert!(offers[0].open && offers[0].run && offers[0].send);
    // A cartridge can be sent but not run here; a web page isn't a file at all.
    let mut cartridge = program(4, "x.rom", true);
    cartridge.kind = FileKind::Cartridge;
    let mut link = program(5, "x", true);
    link.kind = FileKind::Link;
    link.fetchable = false;
    let odd = super::offers(&entry("fake", 1, "X", Status::Available, vec![cartridge, link]));
    assert!(odd[0].send && !odd[0].run);
    assert!(!odd[1].open && odd[1].why_not.is_some());
}

#[test]
fn a_page_loads_its_entry_on_a_thread_and_goes_back_along_its_trail() {
    let mut fake = Fake::new("fake", "page", vec![hit("fake", 1, "Manic Miner", 1983, false)]);
    fake.entries = vec![entry("fake", 3012, "Manic Miner", Status::Available, Vec::new()), entry("fake", 3013, "Jet Set Willy", Status::Available, Vec::new())];
    fake.labels = vec![Label { source: "fake", id: 7, name: "Matthew Smith".into(), kind: Some("Person".into()), country: None, wikipedia: None, site: None, works: vec![hit("fake", 3013, "Jet Set Willy", 1984, false)] }];
    let mut page = EntryPage::new(vec![fake.shared()], Target::Entry("fake", 3012));
    assert!(matches!(page.content, Content::Loading));
    wait(&mut page);
    assert!(matches!(&page.content, Content::Entry(e) if e.title == "Manic Miner"));
    page.go(Target::Label("fake", 7));
    assert!(matches!(page.content, Content::Loading), "looked up again");
    wait(&mut page);
    assert!(matches!(&page.content, Content::Label(l) if l.works.len() == 1));
    page.go(Target::Entry("fake", 3013));
    wait(&mut page);
    assert_eq!(page.trail, [Target::Entry("fake", 3012), Target::Label("fake", 7)]);
    page.back();
    wait(&mut page);
    assert!(matches!(page.content, Content::Label(_)));
    page.back();
    wait(&mut page);
    assert!(matches!(&page.content, Content::Entry(e) if e.id == 3012));
    assert!(page.trail.is_empty());
    page.go(Target::Entry("fake", 99));
    wait(&mut page);
    assert!(matches!(page.content, Content::Failed(_)), "an entry the source hasn't got says so");
    assert!(page.credit().contains("Fakedb"));
    // An entry of a source that's gone.
    let gone = EntryPage::new(Vec::new(), Target::Entry("lost", 1));
    assert!(matches!(gone.content, Content::Failed(_)));
}

#[test]
fn a_fetch_runs_on_a_thread_one_at_a_time_and_reports_why_it_failed() {
    let fake = Fake::new("fake", "fetch", Vec::new()).shared();
    let mut page = EntryPage::new(vec![fake.clone()], Target::Entry("fake", 3012));
    page.fetch(screen(5), Then::Open);
    page.fetch(screen(6), Then::Run);
    assert_eq!(page.fetching.as_ref().unwrap().download.id, 5, "the second is ignored while the first runs");
    let done = wait(&mut page).unwrap();
    assert_eq!(done.then, Then::Open);
    assert!(done.result.unwrap().is_file());
    assert_eq!(*fake.fetched.lock().unwrap(), [5]);
    // A file that mayn't be fetched fails with the reason, and is never asked of the source.
    page.fetch(program(9, "m.tap", false), Then::Run);
    let done = wait(&mut page).unwrap();
    assert_eq!(done.result.unwrap_err(), "Its owner doesn't allow it to be given away.");
    assert_eq!(page.said.as_deref(), Some("Its owner doesn't allow it to be given away."));
    assert_eq!(*fake.fetched.lock().unwrap(), [5]);
}

#[test]
fn an_issues_files_are_kept_under_safe_names_made_from_the_reference() {
    let r = reference("Review", false, 12);
    assert_eq!(issue_file_name(&r, false), "Sinclair User 7.pdf");
    assert_eq!(issue_file_name(&r, true), "Sinclair User 7 page 12.jpg");
    let mut odd = reference("Review", false, 3);
    odd.magazine = "A/B: Mag".into();
    odd.issue_pdf = Some("https://example.invalid/download?id=3".into());
    let name = issue_file_name(&odd, false);
    assert!(name.ends_with(".pdf") && !name.contains('/') && !name.contains(':'), "{name}");
    let download = plain_download("a.pdf", "https://example.invalid/a.pdf");
    assert!(download.fetchable && download.entry == 0 && download.url.as_deref() == Some("https://example.invalid/a.pdf"));
}

#[test]
fn magazine_references_are_grouped_with_type_ins_first() {
    let mut e = entry("fake", 1, "X", Status::Available, Vec::new());
    e.references = vec![reference("Review", false, 5), reference("Advert", false, 9), reference("Review", false, 6), reference("Type-in", true, 30)];
    let groups = grouped_references(&e);
    assert_eq!(groups.iter().map(|(k, l)| (k.as_str(), l.len())).collect::<Vec<_>>(), [("Type-in", 1), ("Advert", 1), ("Review", 2)]);
    let _ = (Instant::now(), Why::Title);
}
