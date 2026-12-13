use super::*;
use crate::catalogue::{Availability as Avail, Entry, Label, Progress, Why};
use crate::catalogue_entry::plain_download;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// A catalogue of the tests' own: a few made-up titles, pictures it writes when asked, and a log of what was asked.
pub(crate) struct Fake {
    pub id: &'static str,
    pub name: &'static str,
    pub machines: &'static [&'static str],
    pub here: AtomicBool,
    pub hits: Vec<Hit>,
    pub entries: Vec<Entry>,
    pub labels: Vec<Label>,
    pub newer: Option<String>,
    pub folder: PathBuf,
    /// The numbers of the downloads fetched, in order.
    pub fetched: Mutex<Vec<i64>>,
    /// The queries searched for.
    pub searched: Mutex<Vec<Query>>,
}

pub(crate) fn dir(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("limoniter-catalogue-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

pub(crate) fn screen(id: i64) -> Download {
    Download { id, entry: id, kind: FileKind::RunningScreen, kind_text: "Running screen".into(), name: format!("{id}.scr"), border: Some(1), ..plain_download("x.scr", "https://example.invalid/x.scr") }
}

pub(crate) fn hit(source: &'static str, id: i64, title: &str, year: i32, with_screen: bool) -> Hit {
    Hit {
        source,
        id,
        title: title.into(),
        year: Some(year),
        publisher: Some("Bug-Byte".into()),
        machine: Some("ZX-Spectrum 48K".into()),
        machines: vec!["spectrum48"],
        genre: None,
        availability: Avail { status: Status::Available, text: String::new() },
        screen: with_screen.then(|| screen(id)),
        why: Why::Title,
        score: 100 - id,
    }
}

impl Fake {
    pub(crate) fn new(id: &'static str, tag: &str, hits: Vec<Hit>) -> Fake {
        Fake { id, name: "Fakedb", machines: &["spectrum48", "zx81"], here: AtomicBool::new(true), hits, entries: Vec::new(), labels: Vec::new(), newer: None, folder: dir(tag), fetched: Mutex::new(Vec::new()), searched: Mutex::new(Vec::new()) }
    }

    pub(crate) fn shared(self) -> Arc<Fake> {
        Arc::new(self)
    }
}

impl Source for Fake {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &'static str {
        self.name
    }
    fn credit(&self) -> String {
        format!("From {}, made up", self.name)
    }
    fn machines(&self) -> &'static [&'static str] {
        self.machines
    }
    fn installed(&self) -> bool {
        self.here.load(Ordering::SeqCst)
    }
    fn download_size(&self) -> u64 {
        27_000_000
    }
    fn fetch_or_update(&self, progress: &Progress) -> Result<(), String> {
        progress.begin(catalogue::Stage::Fetching, 100);
        progress.set_done(50);
        self.here.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn check_for_update(&self) -> Result<Option<String>, String> {
        Ok(self.newer.clone())
    }
    fn search(&self, query: &Query) -> Result<Vec<Hit>, String> {
        self.searched.lock().unwrap().push(query.clone());
        let words = query.text.to_lowercase();
        Ok(self.hits.iter().filter(|h| h.title.to_lowercase().contains(&words)).filter(|h| query.machine.as_deref().is_none_or(|m| h.machines.contains(&m))).cloned().collect())
    }
    fn entry(&self, id: i64) -> Result<Option<Entry>, String> {
        Ok(self.entries.iter().find(|e| e.id == id).cloned())
    }
    fn label(&self, id: i64) -> Result<Option<Label>, String> {
        Ok(self.labels.iter().find(|l| l.id == id).cloned())
    }
    fn recognise(&self, bytes: &[u8], _name: &str) -> Result<Vec<Hit>, String> {
        Ok(if bytes.starts_with(b"KNOWN") { self.hits.iter().take(1).cloned().map(|mut h| {
            h.why = Why::Checksum;
            h
        }).collect() } else { Vec::new() })
    }
    fn fetch_file(&self, download: &Download, _progress: &Progress) -> Result<PathBuf, String> {
        if !download.fetchable {
            return Err(download.refused.clone().unwrap_or_default());
        }
        self.fetched.lock().unwrap().push(download.id);
        let path = self.folder.join(&download.name);
        let mut bytes = vec![0u8; 6912];
        // Something to see: the top of the screen in ink on paper.
        bytes[..32].fill(0xFF);
        bytes[6144..].fill(0b0000_1110);
        std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
        Ok(path)
    }
}

/// Ticks until something is true, or a few seconds have gone.
pub(crate) fn until(state: &mut PanelState, start: Instant, done: impl Fn(&PanelState) -> bool) {
    let mut now = start;
    for _ in 0..400 {
        now += Duration::from_millis(50);
        state.tick(now);
        if done(state) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("it never happened");
}

fn many(count: i64) -> Vec<Hit> {
    (1..=count).map(|i| hit("fake", i, &format!("Manic {i:03}"), 1983, true)).collect()
}

#[test]
fn the_search_waits_for_typing_to_pause_then_runs_on_its_own_thread() {
    let fake = Fake::new("fake", "wait", vec![hit("fake", 1, "Manic Miner", 1983, false), hit("fake", 2, "Jetpac", 1983, false)]).shared();
    let mut state = PanelState::new(vec![fake.clone()]);
    let start = Instant::now();
    state.tick(start);
    assert!(!state.searching(), "nothing typed, nothing to look for");
    state.query = "manic".into();
    state.tick(start + Duration::from_millis(10));
    state.tick(start + Duration::from_millis(200));
    assert!(fake.searched.lock().unwrap().is_empty(), "still typing");
    assert!(state.searching());
    // More typing starts the wait again.
    state.query = "manic m".into();
    state.tick(start + Duration::from_millis(250));
    state.tick(start + Duration::from_millis(500));
    assert!(fake.searched.lock().unwrap().is_empty());
    until(&mut state, start + Duration::from_millis(500), |s| s.done);
    assert_eq!(fake.searched.lock().unwrap().len(), 1, "one search for what was finally typed");
    assert_eq!(fake.searched.lock().unwrap()[0].text, "manic m");
    assert_eq!(state.hits.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(), ["Manic Miner"]);
    // Clearing the box clears the results.
    state.query.clear();
    state.tick(start + Duration::from_secs(5));
    assert!(state.hits.is_empty() && !state.searching());
}

#[test]
fn filters_become_the_query_and_a_filter_alone_lists() {
    let filters = Filters { machine: Some("zx81".into()), from: "1982".into(), to: " 1984 ".into(), availability: Availability::Denied, type_ins_only: true, ..Filters::default() };
    let query = filters.query("  jet ");
    assert_eq!((query.text.as_str(), query.machine.as_deref(), query.years, query.status.clone(), query.type_ins_only), ("jet", Some("zx81"), Some((1982, 1984)), vec![Status::Denied], true));
    assert_eq!(Filters { from: "1985".into(), ..Filters::default() }.query("").years, Some((1985, 2100)));
    assert_eq!(Filters { from: "soon".into(), ..Filters::default() }.query("").years, None);
    assert!(!Filters::default().any() && filters.any());

    let fake = Fake::new("fake", "filters", vec![hit("fake", 1, "Manic Miner", 1983, false)]).shared();
    let mut state = PanelState::new(vec![fake.clone()]);
    state.filters.machine = Some("spectrum48".into());
    let start = Instant::now();
    state.tick(start);
    until(&mut state, start, |s| s.done);
    assert_eq!(fake.searched.lock().unwrap()[0].machine.as_deref(), Some("spectrum48"));
    assert_eq!(state.hits.len(), 1, "no words, but a filter, lists");
}

#[test]
fn a_source_chosen_is_the_only_one_asked() {
    let a = Fake::new("one", "a", vec![hit("one", 1, "Manic Miner", 1983, false)]).shared();
    let b = Fake::new("two", "b", vec![hit("two", 1, "Manic Miner", 1983, false)]).shared();
    let mut state = PanelState::new(vec![a.clone(), b.clone()]);
    state.query = "manic".into();
    state.filters.source = Some("two");
    let start = Instant::now();
    state.tick(start);
    until(&mut state, start, |s| s.done);
    assert!(a.searched.lock().unwrap().is_empty());
    assert_eq!(b.searched.lock().unwrap().len(), 1);
    assert_eq!(state.hits.len(), 1);
    assert_eq!(state.machines(), ["spectrum48", "zx81"]);
}

#[test]
fn results_are_shown_a_page_at_a_time() {
    let fake = Fake::new("fake", "pages", many(100)).shared();
    let mut state = PanelState::new(vec![fake]);
    state.query = "manic".into();
    let start = Instant::now();
    state.tick(start);
    until(&mut state, start, |s| s.done);
    assert_eq!((state.hits.len(), state.visible().len()), (100, PAGE));
    state.show_more();
    assert_eq!(state.visible().len(), 2 * PAGE);
    state.show_more();
    state.show_more();
    assert_eq!(state.visible().len(), 100);
    // A new search starts again at the first page.
    state.query = "manic 05".into();
    until(&mut state, start + Duration::from_secs(1), |s| s.done && s.hits.len() == 10);
    assert_eq!(state.visible().len(), 10);
}

#[test]
fn pictures_are_fetched_one_at_a_time_and_only_for_rows_shown() {
    let fake = Fake::new("fake", "thumbs", many(50)).shared();
    let mut thumbs = Thumbs::new(vec![fake.clone()]);
    let hits = many(50);
    // Nothing shown, nothing fetched.
    for _ in 0..5 {
        thumbs.tick();
    }
    assert!(fake.fetched.lock().unwrap().is_empty());
    // Rows 0 to 2 are on show.
    let mut got = Vec::new();
    for _ in 0..400 {
        for hit in &hits[..3] {
            thumbs.show((hit.source, hit.id), hit.screen.as_ref().unwrap());
        }
        thumbs.tick();
        got.extend(thumbs.take_finished());
        if got.len() == 3 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(*fake.fetched.lock().unwrap(), [1, 2, 3], "in order, the others not asked for");
    assert!(got.iter().all(|(_, image)| image.as_ref().is_some_and(|i| i.size == [320, 240])), "a screen with its border");
    // Shown again, they aren't fetched again; the ones scrolled to are.
    for _ in 0..400 {
        for hit in hits[..3].iter().chain(&hits[10..12]) {
            thumbs.show((hit.source, hit.id), hit.screen.as_ref().unwrap());
        }
        thumbs.tick();
        got.extend(thumbs.take_finished());
        if got.len() == 5 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(*fake.fetched.lock().unwrap(), [1, 2, 3, 11, 12]);
    assert!(thumbs.known(&("fake", 11)) && !thumbs.known(&("fake", 20)));
}

#[test]
fn a_picture_that_cant_be_had_is_tried_once() {
    let fake = Fake::new("fake", "nopicture", Vec::new()).shared();
    let mut thumbs = Thumbs::new(vec![fake.clone()]);
    let denied = Download { fetchable: false, refused: Some("no".into()), ..screen(7) };
    let mut finished = Vec::new();
    for _ in 0..400 {
        thumbs.show(("fake", 7), &denied);
        thumbs.tick();
        finished.extend(thumbs.take_finished());
        if !finished.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(finished.len(), 1);
    assert!(finished[0].1.is_none());
    thumbs.show(("fake", 7), &denied);
    thumbs.tick();
    thumbs.tick();
    assert!(!thumbs.busy() && thumbs.take_finished().is_empty(), "not asked again");
}

#[test]
fn a_source_not_here_is_got_on_a_thread_and_then_searched() {
    let fake = Fake::new("fake", "get", vec![hit("fake", 1, "Manic Miner", 1983, false)]);
    fake.here.store(false, Ordering::SeqCst);
    let fake = fake.shared();
    let mut state = PanelState::new(vec![fake]);
    assert!(!state.any_installed());
    assert_eq!((state.infos[0].name, state.infos[0].size), ("Fakedb", 27_000_000));
    assert_eq!(size_words(27_000_000), "27 MB");
    assert!(state.credits().is_empty(), "only what's here is credited");
    state.get("fake");
    let start = Instant::now();
    until(&mut state, start, |s| s.getting.is_none());
    assert!(state.any_installed());
    assert_eq!(state.said.get("fake").map(String::as_str), Some("Fakedb is ready."));
    assert_eq!(state.credits(), ["From Fakedb, made up"]);
}

#[test]
fn a_newer_source_is_offered_quietly_once_each_run() {
    let mut fake = Fake::new("fake", "update", Vec::new());
    fake.newer = Some("Version 1.0.249".into());
    let mut state = PanelState::new(vec![fake.shared()]);
    let start = Instant::now();
    until(&mut state, start, |s| !s.updates.is_empty());
    assert_eq!(state.updates.get("fake").map(String::as_str), Some("Version 1.0.249"));
}

#[test]
fn a_screen_is_drawn_from_its_file() {
    let dir = dir("image");
    let path = dir.join("a.scr");
    std::fs::write(&path, vec![0u8; 6912]).unwrap();
    assert_eq!(load_image(&path, None).unwrap().size, [256, 192]);
    assert_eq!(load_image(&path, Some(2)).unwrap().size, [320, 240]);
    let png = crate::picture_resize::png_bytes(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255]).unwrap();
    std::fs::write(dir.join("b.png"), png).unwrap();
    assert_eq!(load_image(&dir.join("b.png"), None).unwrap().size, [2, 1]);
    std::fs::write(dir.join("c.gif"), b"GIF89a").unwrap();
    assert!(load_image(&dir.join("c.gif"), None).is_err());
    std::fs::write(dir.join("d.gif"), b"GIF89a\x01\x00\x01\x00\x80\x00\x00\xff\xff\xff\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;").unwrap();
    assert_eq!(load_image(&dir.join("d.gif"), None).unwrap().size, [1, 1], "a GIF, as most running screens are");
}

#[test]
fn a_result_line_says_what_it_is() {
    let mut h = hit("fake", 1, "Manic Miner", 1983, false);
    assert_eq!(hit_line(&h, "ZXDB"), "1983 \u{B7} Bug-Byte \u{B7} ZX-Spectrum 48K \u{B7} ZXDB");
    h.why = Why::Alias("MM".into());
    assert_eq!(why_words(&h).as_deref(), Some("also known as MM"));
}

/// Makes the catalogue the screenshots search: the real dump converted into a folder (`LIMONITER_ZXDB_OUT`, which
/// becomes `zxdb` inside a data folder the program is pointed at). Run with `--ignored`.
#[test]
#[ignore]
fn convert_the_real_dump_for_screenshots() {
    let (Ok(dump), Ok(out)) = (std::env::var("LIMONITER_ZXDB_SQL"), std::env::var("LIMONITER_ZXDB_OUT")) else {
        eprintln!("LIMONITER_ZXDB_SQL and LIMONITER_ZXDB_OUT aren't both set: nothing to do.");
        return;
    };
    let folder = PathBuf::from(out);
    std::fs::create_dir_all(&folder).unwrap();
    let kept = crate::zxdb_import::Kept::default();
    let target = crate::zxdb::database_path(&folder);
    let reader = std::io::BufReader::new(std::fs::File::open(&dump).unwrap());
    crate::zxdb_import::convert(reader, &target, &kept, &Progress::default()).unwrap();
}
