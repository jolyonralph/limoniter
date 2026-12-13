use super::*;

/// A catalogue made up for the tests: its hits are given, and it can be made to fail.
struct Made {
    id: &'static str,
    machines: &'static [&'static str],
    installed: bool,
    online: bool,
    hits: Vec<Hit>,
    fails: bool,
}

impl Source for Made {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &'static str {
        self.id
    }
    fn credit(&self) -> String {
        format!("From {}", self.id)
    }
    fn machines(&self) -> &'static [&'static str] {
        self.machines
    }
    fn installed(&self) -> bool {
        self.installed
    }
    fn online(&self) -> bool {
        self.online
    }
    fn fetch_or_update(&self, _: &Progress) -> Result<(), String> {
        Ok(())
    }
    fn search(&self, _: &Query) -> Result<Vec<Hit>, String> {
        if self.fails { Err(format!("{} is broken", self.id)) } else { Ok(self.hits.clone()) }
    }
    fn entry(&self, _: i64) -> Result<Option<Entry>, String> {
        Ok(None)
    }
    fn label(&self, _: i64) -> Result<Option<Label>, String> {
        Ok(None)
    }
    fn recognise(&self, _: &[u8], _: &str) -> Result<Vec<Hit>, String> {
        if self.fails { Err("broken".into()) } else { Ok(self.hits.clone()) }
    }
    fn fetch_file(&self, _: &Download, _: &Progress) -> Result<PathBuf, String> {
        Err("no files".into())
    }
}

fn hit(source: &'static str, id: i64, title: &str, score: i64, why: Why) -> Hit {
    Hit {
        source,
        id,
        title: title.into(),
        year: None,
        publisher: None,
        machine: None,
        machines: Vec::new(),
        genre: None,
        availability: Availability { status: Status::Available, text: String::new() },
        screen: None,
        why,
        score,
    }
}

fn made(id: &'static str, machines: &'static [&'static str], hits: Vec<Hit>) -> Made {
    Made { id, machines, installed: true, online: false, hits, fails: false }
}

#[test]
fn a_search_asks_the_sources_that_fit_and_merges_best_first() {
    let sinclair: Arc<dyn Source> = Arc::new(made("sinclair", &["spectrum48", "zx81"], vec![hit("sinclair", 1, "Manic Miner", 900, Why::Title), hit("sinclair", 2, "Jet Set Willy", 100, Why::Title)]));
    let commodore: Arc<dyn Source> = Arc::new(made("commodore", &["c64"], vec![hit("commodore", 7, "Manic Miner", 500, Why::Title)]));
    let absent: Arc<dyn Source> = Arc::new(Made { installed: false, ..made("absent", &["c64"], vec![hit("absent", 9, "Anything", 9999, Why::Title)]) });
    let all = [sinclair.clone(), commodore.clone(), absent];
    let found = search(&all, &Query { text: "x".into(), ..Query::default() }).unwrap();
    assert_eq!(found.iter().map(|h| (h.source, h.id)).collect::<Vec<_>>(), [("sinclair", 1), ("commodore", 7), ("sinclair", 2)]);
    let only_c64 = search(&all, &Query { machine: Some("c64".into()), ..Query::default() }).unwrap();
    assert_eq!(only_c64.iter().map(|h| h.id).collect::<Vec<_>>(), [7]);
    assert_eq!(search(&all, &Query { most: 1, ..Query::default() }).unwrap().len(), 1);
    // A source that fails doesn't hide the others; only when every one fails is it an error.
    let broken: Arc<dyn Source> = Arc::new(Made { fails: true, ..made("broken", &["c64"], Vec::new()) });
    assert_eq!(search(&[broken.clone(), commodore], &Query::default()).unwrap().len(), 1);
    assert_eq!(search(&[broken], &Query::default()).unwrap_err(), "broken is broken");
    assert_eq!(source(&all, "sinclair").map(|s| s.credit()), Some("From sinclair".to_string()));
    assert!(source(&all, "nowhere").is_none());
}

#[test]
fn recognising_asks_sources_here_first_and_puts_the_surest_first() {
    let online: Arc<dyn Source> = Arc::new(Made { online: true, ..made("web", &[], vec![hit("web", 1, "A", 0, Why::Checksum)]) });
    let here: Arc<dyn Source> = Arc::new(made("here", &[], vec![hit("here", 2, "B", 0, Why::TapeName("B".into())), hit("here", 3, "C", 0, Why::Checksum)]));
    let broken: Arc<dyn Source> = Arc::new(Made { fails: true, ..made("broken", &[], Vec::new()) });
    let found = recognise(&[online, broken, here], b"bytes", "x.tap");
    assert_eq!(found.iter().map(|h| (h.source, h.id)).collect::<Vec<_>>(), [("here", 3), ("web", 1), ("here", 2)]);
    assert!(Why::Checksum.certainty() > Why::FileName(String::new()).certainty());
    assert!(Why::FileName(String::new()).certainty() > Why::TapeName(String::new()).certainty());
    assert!(Why::TapeName(String::new()).certainty() > Why::Title.certainty());
}

#[test]
fn issues_have_names_dates_and_page_scans() {
    let issue = Issue {
        source: "zxdb",
        id: 1,
        magazine_id: 2,
        magazine: "Crash".into(),
        number: Some(12),
        volume: None,
        year: Some(1985),
        month: Some(1),
        day: None,
        special: Some("Christmas Special 1984/85".into()),
        supplement: None,
        cover_page: 1,
        pdf: None,
        translation: None,
        page_pattern: Some("https://example.com/Issue12/Crash12{p5}.jpg".into()),
        files: Vec::new(),
    };
    assert_eq!(issue.page_scan(7).as_deref(), Some("https://example.com/Issue12/Crash1200007.jpg"));
    assert_eq!(issue.page_scan(123456).as_deref(), Some("https://example.com/Issue12/Crash12123456.jpg"));
    assert_eq!(Issue { page_pattern: None, ..issue.clone() }.page_scan(1), None);
    assert_eq!(issue.name(), "12, Christmas Special 1984/85");
    assert_eq!(Issue { volume: Some(2), special: None, ..issue.clone() }.name(), "volume 2, number 12");
    assert_eq!(issue.date(), "January 1985");
    assert_eq!(date_words(Some(1984), Some(3), Some(5)), "5 March 1984");
    assert_eq!(date_words(Some(1984), None, Some(5)), "1984");
    assert_eq!(date_words(None, None, None), "");
    assert_eq!(date_words(Some(1984), Some(13), None), "1984", "a month that isn't one is left out");
}

#[test]
fn progress_is_shared_with_a_job_on_its_own_thread() {
    let job = Job::start("catalogue-test", |progress: &Progress| {
        progress.begin(Stage::Fetching, 2_000_000);
        progress.set_done(500_000);
        assert_eq!(progress.describe(), "Fetching: 0.5 of 2.0 MB");
        assert_eq!(progress.fraction(), Some(0.25));
        progress.begin(Stage::Indexing, 0);
        assert_eq!(progress.fraction(), None);
        Ok(42)
    });
    let answer = loop {
        if let Some(answer) = job.result() {
            break answer;
        }
        std::thread::yield_now();
    };
    assert_eq!(answer, Ok(42));
    assert_eq!(job.progress.stage(), Stage::Finished);
    let failing: Job<()> = Job::start("catalogue-test-fails", |progress: &Progress| if progress.stopping() { Err("stopped".into()) } else { Err("failed".into()) });
    let answer = loop {
        if let Some(answer) = failing.result() {
            break answer;
        }
        std::thread::yield_now();
    };
    assert_eq!(answer, Err("failed".to_string()));
    let progress = Progress::default();
    assert!(!progress.stopping());
    progress.stop();
    assert!(progress.stopping());
    assert_eq!(progress.describe(), "Starting…");
}

#[test]
fn entries_find_their_pictures_and_programs() {
    let download = |id, kind, fetchable| Download {
        id,
        entry: 1,
        kind,
        kind_text: String::new(),
        machine: None,
        size: None,
        md5: None,
        link: String::new(),
        url: None,
        name: String::new(),
        fetchable,
        refused: None,
        release: 0,
        year: None,
        demo: false,
        border: None,
        comments: None,
    };
    let entry = Entry {
        source: "zxdb",
        id: 1,
        title: "Test".into(),
        machine: None,
        machines: Vec::new(),
        year: None,
        genre: None,
        players: None,
        language: None,
        availability: Availability { status: Status::Available, text: String::new() },
        authors: Vec::new(),
        releases: vec![Release { number: 0, year: None, month: None, day: None, publishers: vec![LabelRef { id: 5, name: "Pub".into() }], price: None }],
        aliases: Vec::new(),
        downloads: vec![download(1, FileKind::Tape, true), download(2, FileKind::LoadingScreen, true), download(3, FileKind::Inlay, true), download(4, FileKind::Snapshot, false), download(5, FileKind::RunningScreen, true)],
        references: Vec::new(),
        relations: Vec::new(),
        remakes: Vec::new(),
        notes: Vec::new(),
    };
    assert_eq!(entry.pictures().iter().map(|d| d.id).collect::<Vec<_>>(), [2, 3, 5]);
    assert_eq!(entry.screen().map(|d| d.id), Some(5), "the running screen over the loading screen");
    assert_eq!(entry.programs().iter().map(|d| d.id).collect::<Vec<_>>(), [1]);
    assert_eq!(entry.publishers()[0].name, "Pub");
    assert!(FileKind::Archive.is_program() && !FileKind::Inlay.is_program() && FileKind::Map.is_picture());
    assert!(!Availability { status: Status::Denied, text: String::new() }.programs_fetchable());
}
