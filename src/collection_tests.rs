use super::*;
use crate::catalogue::Progress;
use crate::catalogue_dat::DatSource;
use std::time::Duration;

const MANIC: &[u8] = b"Manic Miner as a tape: pretend these are the bytes of the file";
const JETPAC: &[u8] = b"Jetpac as a tape, 16K of it, more or less";
const FORGERY: &[u8] = b"Manic Miner as a tape: pretend these are the bytes of the fil3";

/// A folder of the test's own, empty (named apart from the other tests', which share the process).
fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-collection-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(folder: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = folder.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();
    path
}

fn sums(bytes: &[u8]) -> Sums {
    Sums::of(bytes)
}

/// A TOSEC list, with Manic Miner and Jetpac, and an odd ending of its own to find files by.
fn dat() -> String {
    let (m, j) = (sums(MANIC), sums(JETPAC));
    format!(
        r#"<?xml version="1.0"?>
<datafile>
	<header><name>Sinclair ZX Spectrum - Games - [TZX]</name><category>TOSEC</category><version>2025-01-15</version><author>Test</author></header>
	<game name="Manic Miner v1.1 (1983)(Bug-Byte)(GB)(48K)">
		<rom name="Manic Miner v1.1 (1983)(Bug-Byte)(GB)(48K).tzx" size="{}" crc="{:08x}" md5="{}" sha1="{}"/>
	</game>
	<game name="Jetpac (1983)(Ultimate Play The Game)(16K)">
		<rom name="Jetpac (1983)(Ultimate Play The Game)(16K).quux" size="{}" crc="{:08x}" md5="{}" sha1="{}"/>
	</game>
</datafile>
"#,
        MANIC.len(),
        m.crc,
        m.md5,
        m.sha1,
        JETPAC.len(),
        j.crc,
        j.md5,
        j.sha1
    )
}

/// A catalogue folder holding the list, and the collection in it.
fn setup(name: &str) -> (PathBuf, Collection, Vec<Arc<dyn Source>>) {
    let folder = temp(name);
    let list = write(&folder, "list.dat", dat().as_bytes());
    crate::catalogue_dat::add_lists(&folder, &[list], &Progress::default()).unwrap();
    let sources: Vec<Arc<dyn Source>> = vec![Arc::new(DatSource::new(folder.clone()))];
    (folder.clone(), Collection::new(folder), sources)
}

fn scan(collection: &Collection, sources: &[Arc<dyn Source>]) -> ScanReport {
    collection.scan(&[], sources, &Progress::default(), &Live::default()).unwrap()
}

#[test]
fn files_are_matched_by_checksum_whatever_they_are_called() {
    let (_, collection, sources) = setup("matched");
    let games = temp("matched-games");
    write(&games, "manic.tzx", MANIC);
    write(&games, "deep/down/Whatever it was called.bin", MANIC);
    write(&games, "fake.tzx", FORGERY);
    write(&games, "readme.txt", b"not a program");
    assert!(collection.add_folder(&games).unwrap());
    let report = scan(&collection, &sources);
    assert_eq!((report.read, report.unchanged, report.unreadable), (3, 0, 0), "the text file isn't one of the kinds looked at");
    assert_eq!(collection.counts().unwrap(), Counts { matched: 2, unmatched: 1 });
    let unknown = collection.unmatched(10, 0).unwrap();
    assert_eq!(unknown.len(), 1);
    assert_eq!(unknown[0].name, "fake.tzx");
    assert_eq!(unknown[0].size, FORGERY.len() as u64);
    // What each match says, and what the list calls the file.
    let hit = collection.search(&Query { text: "manic".into(), ..Query::default() }).unwrap();
    assert_eq!(hit.len(), 2, "both copies");
    assert_eq!(hit[0].why, Why::Title);
    assert_eq!((hit[0].year, hit[0].machines.contains(&"spectrum48")), (Some(1983), true));
    let entry = collection.entry(hit[0].id).unwrap().unwrap();
    assert!(entry.notes.iter().any(|n| n.text.contains("named Manic Miner v1.1 (1983)(Bug-Byte)(GB)(48K).tzx in the list")), "{:?}", entry.notes);
    assert!(entry.notes.iter().any(|n| n.kind == "Checksums" && n.text.contains(&sums(MANIC).sha1)));
}

#[test]
fn the_endings_looked_for_come_from_the_catalogues_files() {
    let (folder, _, sources) = setup("endings");
    let endings = wanted_endings(&folder);
    assert!(endings.contains("tzx") && endings.contains("zip") && endings.contains("adf") && endings.contains("sfc") && endings.contains("d64"));
    // The list's own odd ending is found in the list, not written here.
    assert!(endings.contains("quux"));
    assert!(!endings.contains("txt") && !endings.contains("jpg"));
    let games = temp("endings-games");
    write(&games, "jetpac.quux", JETPAC);
    let collection = Collection::new(folder);
    collection.add_folder(&games).unwrap();
    scan(&collection, &sources);
    assert_eq!(collection.counts().unwrap().matched, 1);
}

#[test]
fn files_inside_zips_are_found_and_a_zip_a_catalogue_knows_is_matched_whole() {
    let (_, collection, sources) = setup("zips");
    let games = temp("zips-games");
    let zip = crate::geo_shp::zip_write(&[("Manic.tzx".to_string(), MANIC.to_vec()), ("notes.txt".to_string(), b"hello".to_vec()), ("sub/Jetpac.quux".to_string(), JETPAC.to_vec()), ("Odd.tzx".to_string(), FORGERY.to_vec())]);
    write(&games, "one-game-a-zip.zip", &zip);
    collection.add_folder(&games).unwrap();
    let report = scan(&collection, &sources);
    assert_eq!(report.read, 1, "one file on disk");
    assert_eq!(collection.counts().unwrap(), Counts { matched: 2, unmatched: 1 });
    let found = collection.search(&Query { text: "jetpac".into(), ..Query::default() }).unwrap();
    assert_eq!(found.len(), 1);
    // Fetching a file inside a zip unpacks it, and gives it again without unpacking twice.
    let entry = collection.entry(found[0].id).unwrap().unwrap();
    let download = &entry.downloads[0];
    assert!(download.link.contains("sub/Jetpac.quux in "), "{}", download.link);
    let path = collection.fetch_file(download, &Progress::default()).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), JETPAC);
    assert_eq!(collection.fetch_file(download, &Progress::default()).unwrap(), path);
}

#[test]
fn a_zip_that_zxdb_knows_is_matched_by_its_whole_checksum() {
    let (zxdb_folder, db) = crate::zxdb::tests::sample("collection-zxdb");
    drop(db);
    let zxdb: Arc<dyn Source> = Arc::new(crate::zxdb::Zxdb::new(zxdb_folder));
    let folder = temp("zxdb");
    let collection = Collection::new(folder.clone());
    let games = temp("zxdb-games");
    write(&games, "whatever.zip", &crate::zxdb::tests::jsw_zip());
    collection.add_folder(&games).unwrap();
    let report = collection.scan(&[], std::slice::from_ref(&zxdb), &Progress::default(), &Live::default()).unwrap();
    assert_eq!(report.read, 1);
    // The zip is matched to Jet Set Willy; the tape inside it, which ZXDB doesn't record on its own, is not.
    let found = collection.search(&Query { text: "jet set".into(), ..Query::default() }).unwrap();
    assert_eq!(found.len(), 2, "the zip by its title, the tape inside it by its name: {found:?}");
    assert_eq!(found[0].title, "Jet Set Willy");
    assert!(matches!(found[1].why, Why::FileName(_)));
    assert_eq!(collection.owned("zxdb", 2590).len(), 1);
    assert!(collection.owned("zxdb", 3012).is_empty());
    assert!(collection.owned("collection", 2590).is_empty());
}

#[test]
fn a_disk_atari_legend_knows_is_matched_by_sha_512() {
    let (al_folder, _) = crate::atari_legend::tests::sample("collection-al");
    let al: Arc<dyn Source> = Arc::new(crate::atari_legend::AtariLegend::new(al_folder));
    let collection = Collection::new(temp("al"));
    let games = temp("al-games");
    write(&games, "turrican2-disk1.st", crate::atari_legend::tests::DISK);
    write(&games, "other.st", b"a disk nobody has heard of");
    collection.add_folder(&games).unwrap();
    collection.scan(&[], std::slice::from_ref(&al), &Progress::default(), &Live::default()).unwrap();
    assert_eq!(collection.counts().unwrap(), Counts { matched: 1, unmatched: 1 });
    let found = collection.search(&Query { text: "turrican".into(), ..Query::default() }).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].machines, ["atarist"]);
}

#[test]
fn a_rescan_reads_only_what_changed() {
    let (_, collection, sources) = setup("incremental");
    let games = temp("incremental-games");
    let manic = write(&games, "manic.tzx", MANIC);
    write(&games, "jetpac.quux", JETPAC);
    collection.add_folder(&games).unwrap();
    assert_eq!(scan(&collection, &sources).read, 2);
    let again = scan(&collection, &sources);
    assert_eq!((again.read, again.unchanged), (0, 2), "nothing was read twice");
    // The same size but changed (a later time) is read again, and no longer matches.
    std::fs::write(&manic, FORGERY).unwrap();
    let later = std::time::SystemTime::now() + Duration::from_secs(30);
    std::fs::File::options().write(true).open(&manic).unwrap().set_modified(later).unwrap();
    let third = scan(&collection, &sources);
    assert_eq!((third.read, third.unchanged), (1, 1));
    assert_eq!(collection.counts().unwrap(), Counts { matched: 1, unmatched: 1 });
    // A file that's gone from its folder is taken out.
    std::fs::remove_file(&manic).unwrap();
    let fourth = scan(&collection, &sources);
    assert_eq!((fourth.gone, fourth.read), (1, 0));
    assert_eq!(collection.counts().unwrap(), Counts { matched: 1, unmatched: 0 });
}

#[test]
fn files_are_matched_again_when_a_catalogue_is_updated() {
    struct Moving(Mutex<String>);
    impl Source for Moving {
        fn id(&self) -> &'static str {
            "moving"
        }
        fn name(&self) -> &'static str {
            "Moving"
        }
        fn credit(&self) -> String {
            String::new()
        }
        fn machines(&self) -> &'static [&'static str] {
            &["spectrum48"]
        }
        fn installed(&self) -> bool {
            true
        }
        fn fetch_or_update(&self, _: &Progress) -> Result<(), String> {
            Ok(())
        }
        fn about(&self) -> Option<String> {
            Some(self.0.lock().unwrap().clone())
        }
        fn search(&self, _: &Query) -> Result<Vec<Hit>, String> {
            Ok(Vec::new())
        }
        fn entry(&self, _: i64) -> Result<Option<Entry>, String> {
            Ok(None)
        }
        fn label(&self, _: i64) -> Result<Option<Label>, String> {
            Ok(None)
        }
        fn recognise(&self, bytes: &[u8], _: &str) -> Result<Vec<Hit>, String> {
            // Knows the file only from version 2 on.
            if bytes != MANIC || *self.0.lock().unwrap() != "2" {
                return Ok(Vec::new());
            }
            Ok(vec![Hit {
                source: "moving",
                id: 5,
                title: "Manic Miner".into(),
                year: Some(1983),
                publisher: None,
                machine: None,
                machines: vec!["spectrum48"],
                genre: None,
                availability: Availability { status: Status::Available, text: String::new() },
                screen: None,
                why: Why::Checksum,
                score: 1,
            }])
        }
        fn fetch_file(&self, _: &Download, _: &Progress) -> Result<PathBuf, String> {
            Err(String::new())
        }
    }
    let moving = Arc::new(Moving(Mutex::new("1".into())));
    let sources: Vec<Arc<dyn Source>> = vec![moving.clone()];
    let collection = Collection::new(temp("stale"));
    let games = temp("stale-games");
    write(&games, "manic.tzx", MANIC);
    collection.add_folder(&games).unwrap();
    assert_eq!(scan(&collection, &sources).read, 1);
    assert_eq!(collection.counts().unwrap(), Counts { matched: 0, unmatched: 1 });
    assert!(!collection.stale(&sources));
    *moving.0.lock().unwrap() = "2".into();
    assert!(collection.stale(&sources), "the catalogue changed since the file was matched");
    let again = scan(&collection, &sources);
    assert_eq!((again.read, again.unchanged), (1, 0), "matched afresh although the file didn't change");
    assert_eq!(collection.counts().unwrap(), Counts { matched: 1, unmatched: 0 });
    assert!(!collection.stale(&sources));
    assert_eq!(collection.owned("moving", 5).len(), 1);
}

#[test]
fn removing_a_folder_takes_its_files_away() {
    let (_, collection, sources) = setup("remove");
    let (a, b) = (temp("remove-a"), temp("remove-b"));
    write(&a, "manic.tzx", MANIC);
    write(&b, "jetpac.quux", JETPAC);
    collection.add_folder(&a).unwrap();
    collection.add_folder(&b).unwrap();
    scan(&collection, &sources);
    assert_eq!(collection.counts().unwrap().matched, 2);
    assert!(collection.installed());
    let folders = collection.folders().unwrap();
    assert_eq!(folders.len(), 2);
    assert_eq!(folders[0].files, 1);
    collection.remove_folder(folders[0].id).unwrap();
    assert_eq!(collection.counts().unwrap().matched, 1);
    assert!(collection.search(&Query { text: "manic".into(), ..Query::default() }).unwrap().is_empty());
    assert_eq!(collection.search(&Query { text: "jetpac".into(), ..Query::default() }).unwrap().len(), 1);
    collection.remove_folder(folders[1].id).unwrap();
    assert!(!collection.installed(), "nothing left, so it isn't a catalogue to search");
}

#[test]
fn folders_inside_chosen_ones_are_not_added_twice() {
    let (_, collection, _) = setup("nested");
    let outer = temp("nested-outer");
    let inner = outer.join("inner");
    std::fs::create_dir_all(&inner).unwrap();
    assert!(collection.add_folder(&inner).unwrap());
    assert!(collection.add_folder(&outer).unwrap(), "the outer takes the inner's place");
    assert_eq!(collection.folders().unwrap().len(), 1);
    assert!(!collection.add_folder(&inner).unwrap(), "already covered");
    assert!(collection.add_folder(&outer.join("nothing here")).is_err());
}

#[test]
fn search_finds_matched_files_by_title_and_the_others_by_name() {
    let (_, collection, sources) = setup("search");
    let games = temp("search-games");
    write(&games, "a.tzx", MANIC);
    write(&games, "My Own Game.tzx", FORGERY);
    write(&games, "jetpac.quux", JETPAC);
    collection.add_folder(&games).unwrap();
    scan(&collection, &sources);
    let search = |text: &str| collection.search(&Query { text: text.into(), ..Query::default() }).unwrap();
    let by_title = search("manic miner");
    assert_eq!((by_title.len(), by_title[0].title.as_str(), by_title[0].source), (1, "Manic Miner", "collection"));
    let by_name = search("own game");
    assert_eq!((by_name.len(), by_name[0].title.as_str()), (1, "My Own Game.tzx"));
    assert!(matches!(by_name[0].why, Why::FileName(_)));
    assert_eq!(search("").len(), 3, "everything, when nothing is asked and nothing filtered");
    assert_eq!(search("100% wrong_").len(), 0, "wildcards are plain letters");
    let filtered = |machine: &str, years: Option<(i32, i32)>| collection.search(&Query { machine: Some(machine.into()), years, ..Query::default() }).unwrap().len();
    assert_eq!(filtered("spectrum48", None), 2);
    assert_eq!(filtered("c64", None), 0);
    assert_eq!(filtered("spectrum48", Some((1983, 1983))), 2);
    assert_eq!(filtered("spectrum48", Some((1990, 1991))), 0);
    assert!(collection.search(&Query { genre: Some("Arcade".into()), ..Query::default() }).unwrap().is_empty());
    assert_eq!(collection.search(&Query { text: "manic".into(), most: 1, ..Query::default() }).unwrap().len(), 1);
}

#[test]
fn the_entry_offers_the_file_and_other_entries_say_it_is_yours() {
    let (folder, collection, sources) = setup("entry");
    let games = temp("entry-games");
    let place = write(&games, "manic.tzx", MANIC);
    collection.add_folder(&games).unwrap();
    scan(&collection, &sources);
    let hit = collection.search(&Query { text: "manic".into(), ..Query::default() }).unwrap().remove(0);
    let entry = collection.entry(hit.id).unwrap().unwrap();
    assert_eq!((entry.title.as_str(), entry.source, entry.availability.status), ("Manic Miner", "collection", Status::Available));
    let offers = crate::catalogue_entry::offers(&entry);
    assert_eq!(offers.len(), 1);
    assert!(offers[0].open && offers[0].run && offers[0].send, "the same Open, Run and Send as a fetched file");
    assert_eq!(collection.fetch_file(&entry.downloads[0], &Progress::default()).unwrap(), place);
    // The list's own entry for it says the file is in the collection.
    let dats = &sources[0];
    let dat_hit = dats.search(&Query { text: "manic".into(), ..Query::default() }).unwrap().remove(0);
    let mut all = sources.clone();
    all.push(Arc::new(Collection::new(folder)));
    let mut page = crate::catalogue_entry::EntryPage::new(all, crate::catalogue_entry::Target::Entry("dats", dat_hit.id));
    for _ in 0..400 {
        page.tick();
        if !matches!(page.content, crate::catalogue_entry::Content::Loading) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(page.owned.len(), 1);
    assert_eq!(page.owned[0].link, place.to_string_lossy());
    // Fetching it from the page opens your copy, in place.
    page.fetch_from("collection", page.owned[0].clone(), crate::catalogue_entry::Then::Open);
    let done = loop {
        if let Some(done) = page.tick() {
            break done;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(done.result.unwrap(), place);
    // And the page of the collection's own entry has nothing of its own to add.
    assert!(collection.owned("collection", hit.id).is_empty());
    // A file gone from disk says so instead of failing without a word.
    std::fs::remove_file(&place).unwrap();
    let why = collection.fetch_file(&entry.downloads[0], &Progress::default()).unwrap_err();
    assert!(why.contains("isn't there any more"), "{why}");
}

#[test]
fn a_file_opened_in_limoniter_is_recognised_from_the_collection() {
    let (_, collection, sources) = setup("recognise");
    let games = temp("recognise-games");
    write(&games, "manic.tzx", MANIC);
    collection.add_folder(&games).unwrap();
    scan(&collection, &sources);
    let hits = collection.recognise(MANIC, "anything.tzx").unwrap();
    assert_eq!((hits.len(), hits[0].why.clone(), hits[0].title.as_str()), (1, Why::Checksum, "Manic Miner"));
    assert!(collection.recognise(FORGERY, "anything.tzx").unwrap().is_empty());
    let mut all = sources.clone();
    all.push(Arc::new(Collection::new(collection.folder.clone())));
    let found = crate::catalogue::recognise(&all, MANIC, "x.tzx");
    assert!(found.iter().any(|h| h.source == "collection") && found.iter().any(|h| h.source == "dats"));
}

#[test]
fn a_scan_that_is_stopped_keeps_what_was_there() {
    let (_, collection, sources) = setup("stop");
    let games = temp("stop-games");
    let manic = write(&games, "manic.tzx", MANIC);
    write(&games, "jetpac.quux", JETPAC);
    collection.add_folder(&games).unwrap();
    scan(&collection, &sources);
    std::fs::remove_file(&manic).unwrap();
    let progress = Progress::default();
    progress.stop();
    let report = collection.scan(&[], &sources, &progress, &Live::default()).unwrap();
    assert!(report.stopped);
    assert_eq!(report.gone, 0, "a scan that didn't see everything doesn't conclude that anything is gone");
    assert_eq!(collection.counts().unwrap().matched, 2);
    assert_eq!(scan(&collection, &sources).gone, 1, "and the next whole one does");
}

#[test]
fn what_cant_be_read_or_is_too_big_is_counted_and_a_missing_folder_keeps_its_files() {
    let (_, collection, sources) = setup("trouble");
    let games = temp("trouble-games");
    write(&games, "fine.tzx", MANIC);
    write(&games, "broken.zip", b"PK this is not really a zip");
    let big = std::fs::File::create(games.join("huge.tzx")).unwrap();
    big.set_len(MOST_FILE + 1).unwrap();
    drop(big);
    collection.add_folder(&games).unwrap();
    let report = scan(&collection, &sources);
    assert_eq!((report.too_big, report.unreadable), (1, 1), "{report:?}");
    assert_eq!(collection.counts().unwrap().matched, 1);
    // The folder goes away (a network share that's down): its files stay, and the scan says it couldn't look.
    let moved = games.with_extension("away");
    std::fs::rename(&games, &moved).unwrap();
    let report = scan(&collection, &sources);
    assert_eq!((report.unreadable, report.gone), (1, 0));
    assert_eq!(collection.counts().unwrap().matched, 1);
}

#[test]
fn the_panel_looks_through_a_folder_on_a_thread_and_can_be_stopped() {
    let (folder, _, sources) = setup("panel");
    let games = temp("panel-games");
    write(&games, "manic.tzx", MANIC);
    write(&games, "fake.tzx", FORGERY);
    let mut panel = crate::collection_panel::CollectionPanel::new(Some(folder));
    panel.add(&games, &sources);
    assert!(panel.busy() || !panel.folders.is_empty());
    let mut finished = false;
    for _ in 0..600 {
        if panel.tick(&sources) {
            finished = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(finished, "the look through finished");
    assert!(!panel.busy());
    assert_eq!((panel.counts.matched, panel.counts.unmatched, panel.folders.len()), (1, 1, 1));
    assert!(panel.said.as_deref().unwrap_or("").starts_with("Done: 2 files read"), "{:?}", panel.said);
    // Adding a folder that's inside this one says so.
    panel.add(&games.join("nothing"), &sources);
    assert!(panel.said.is_some());
    // Stopping: the job is asked, and ends.
    panel.scan(Vec::new(), &sources);
    panel.stop();
    for _ in 0..600 {
        if panel.tick(&sources) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!panel.busy());
    // Removing the folder empties the lot.
    let id = panel.folders[0].id;
    panel.remove(id, &sources);
    assert_eq!((panel.folders.len(), panel.counts.matched), (0, 0));
}

/// Times a look through a real folder: set `COLLECTION_TIME_FOLDER` and run with `--ignored --nocapture`.
#[test]
#[ignore]
fn time_a_real_folder() {
    let Some(real) = std::env::var_os("COLLECTION_TIME_FOLDER") else { return };
    let (_, collection, sources) = setup("timing");
    collection.add_folder(Path::new(&real)).unwrap();
    for pass in ["first", "second"] {
        let started = std::time::Instant::now();
        let report = scan(&collection, &sources);
        println!("{pass} scan: {:?}, {report:?}, {:?}", started.elapsed(), collection.counts().unwrap());
    }
}
