use super::*;
use crate::catalogue::Source;
use std::sync::atomic::{AtomicU32, Ordering};

static NEXT: AtomicU32 = AtomicU32::new(0);

/// A folder of this test's own, under the test run's data folder.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-test-data-{}", std::process::id())).join("scene").join(format!("{name}-{}", NEXT.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Pouët's answers, written from its documented shapes (made up, small).
pub(crate) const SEARCH: &str = r#"{"success": true, "results": {
  "101": {"id": "101", "name": "BBR Demodisk 19", "type": "demo", "releaseDate": "1989-06-01", "voteup": "3",
    "download": "https://files.scene.org/view/demos/groups/bbr/demodisk19.zip", "party_year": "0", "party_place": "0",
    "groups": [{"id": "297", "name": "Byte Brigade", "acronym": "BBR"}], "types": ["demo"],
    "platforms": {"73": {"name": "Amiga OCS/ECS", "slug": "amigaocsecs"}}, "party": null},
  "102": {"id": "102", "name": "BBR Demodisk 19 (Windows)", "type": "demo", "releaseDate": "2001-01-01",
    "download": "https://files.scene.org/view/demos/groups/bbr/win.zip", "groups": [],
    "platforms": {"68": {"name": "Windows", "slug": "windows"}}, "party": null},
  "103": {"id": "103", "name": "Crack Intro", "type": "cracktro", "releaseDate": "1987-00-00",
    "download": "http://example.org/crack.d64", "party_year": "1987", "party_place": "2",
    "groups": [{"id": "5", "name": "Fairlight", "acronym": "FLT"}],
    "platforms": {"76": {"name": "Commodore 64", "slug": "c64"}}, "party": {"id": "9", "name": "Some Party"}}
}}"#;

pub const PROD: &str = r#"{"success": true, "prod": {"id": "101", "name": "BBR Demodisk 19", "type": "demo", "releaseDate": "1989-06-01",
  "download": "https://files.scene.org/view/demos/groups/bbr/demodisk19.zip",
  "downloadLinks": [{"type": "mirror", "link": "http://example.org/elsewhere.adf"}],
  "party_year": "1989", "party_place": "3", "party_compo_name": "amiga demo",
  "party": {"id": "7", "name": "The Party"}, "screenshot": "https://content.pouet.net/files/screenshots/00000/00000101.gif",
  "groups": [{"id": "297", "name": "Byte Brigade", "acronym": "BBR"}],
  "platforms": {"73": {"name": "Amiga OCS/ECS", "slug": "amigaocsecs"}}}}"#;

const GROUP: &str = r#"{"success": true, "group": {"id": "297", "name": "Byte Brigade", "prods": [
  {"id": "101", "name": "BBR Demodisk 19", "type": "demo", "releaseDate": "1989-06-01", "download": "", "groups": [], "platforms": {"73": {"name": "Amiga OCS/ECS"}}},
  {"id": "102", "name": "Only Windows", "type": "demo", "releaseDate": "2001-01-01", "groups": [], "platforms": {"68": {"name": "Windows"}}}]}}"#;

fn resolved(size: u64) -> String {
    format!(r#"{{"success": true, "viewURL": "https://files.scene.org/view/demos/groups/bbr/demodisk19.zip", "info": {{"filename": "demodisk19.zip", "size": {size}}}}}"#)
}

/// A canned web with every answer written to a file under `dir`.
pub(crate) fn canned(dir: &Path, pages: &[(&str, Vec<u8>)]) -> Arc<Canned> {
    let mut map = HashMap::new();
    for (n, (address, bytes)) in pages.iter().enumerate() {
        let path = dir.join(format!("recorded-{n}"));
        std::fs::write(&path, bytes).unwrap();
        map.insert(address.to_string(), path);
    }
    Arc::new(Canned { pages: map, asked: Mutex::new(Vec::new()) })
}

pub fn recorded(dir: &Path) -> Arc<Canned> {
    canned(dir, &[(&search_url("BBR Demodisk 19"), SEARCH.as_bytes().to_vec()), (&prod_url(101), PROD.as_bytes().to_vec()), (&group_url(297), GROUP.as_bytes().to_vec())])
}

fn query(text: &str) -> Query {
    Query { text: text.to_string(), ..Query::default() }
}

#[test]
fn a_production_is_read_from_pouets_answer() {
    let prods = parse_search(SEARCH.as_bytes()).unwrap();
    assert_eq!(prods.len(), 3);
    let first = &prods[0];
    assert_eq!((first.id, first.name.as_str(), first.year, first.month, first.day), (101, "BBR Demodisk 19", Some(1989), Some(6), Some(1)));
    assert_eq!(first.groups, vec![(297, "Byte Brigade".to_string(), Some("BBR".to_string()))]);
    assert_eq!(first.machines, vec!["amiga"]);
    // A date with zeros in it gives only what is known, and a party "0" is none.
    assert_eq!(prods[2].year, Some(1987));
    assert_eq!(prods[2].month, None);
    assert_eq!(prods[2].place, Some(2));
    assert_eq!(prods[0].party_year, None);
    assert!(prods[1].machines.is_empty(), "Windows isn't a machine Limoniter knows");
    assert!(parse_search(b"not json").is_err());
}

#[test]
fn a_search_keeps_machines_limoniter_knows_best_first() {
    let dir = folder("search");
    let scene = Scene::with_web(dir.join("data"), recorded(&dir));
    let hits = scene.search(&query("BBR Demodisk 19")).unwrap();
    assert_eq!(hits.iter().map(|h| h.id).collect::<Vec<_>>(), vec![101, 103], "the Windows one is left out, and the title that is the search comes first");
    let hit = &hits[0];
    assert_eq!((hit.source, hit.title.as_str(), hit.year), ("scene", "BBR Demodisk 19", Some(1989)));
    assert_eq!(hit.publisher.as_deref(), Some("Byte Brigade"));
    assert_eq!(hit.machines, vec!["amiga"]);
    assert_eq!(hit.availability.status, Status::Available);
    // A machine filter, and the years, narrow it.
    assert_eq!(scene.search(&Query { machine: Some("c64".into()), ..query("BBR Demodisk 19") }).unwrap().iter().map(|h| h.id).collect::<Vec<_>>(), vec![103]);
    assert!(scene.search(&Query { years: Some((1990, 1995)), ..query("BBR Demodisk 19") }).unwrap().is_empty());
    assert_eq!(scene.search(&Query { years: Some((1989, 1989)), ..query("BBR Demodisk 19") }).unwrap().len(), 1);
    // Too little to ask the web with: nothing, and no request.
    assert!(scene.search(&query("a")).unwrap().is_empty());
}

#[test]
fn something_not_on_scene_org_is_listed_as_elsewhere() {
    let dir = folder("elsewhere");
    let scene = Scene::with_web(dir.join("data"), canned(&dir, &[(&search_url("crack"), SEARCH.as_bytes().to_vec())]));
    let hits = scene.search(&query("crack")).unwrap();
    assert_eq!(hits[0].id, 103, "the title that has the word comes first");
    assert_eq!(hits[0].availability.status, Status::Elsewhere);
    assert_eq!(hits[1].availability.status, Status::Available);
}

#[test]
fn answers_are_kept_so_asking_again_costs_nothing() {
    let dir = folder("cache");
    let web = recorded(&dir);
    let scene = Scene::with_web(dir.join("data"), web.clone());
    scene.search(&query("BBR Demodisk 19")).unwrap();
    scene.search(&query("BBR Demodisk 19")).unwrap();
    scene.entry(101).unwrap();
    scene.entry(101).unwrap();
    assert_eq!(web.asked.lock().unwrap().len(), 2, "one search and one page, each asked once");
    assert!(dir.join("data").join("api").is_dir());
    // A new run of the program (a new source on the same folder) still has them.
    let again = Scene::with_web(dir.join("data"), canned(&dir, &[]));
    assert_eq!(again.search(&query("BBR Demodisk 19")).unwrap()[0].id, 101);
}

#[test]
fn an_unreachable_web_is_an_error_not_a_panic() {
    let dir = folder("offline");
    let scene = Scene::with_web(dir.join("data"), canned(&dir, &[]));
    assert!(scene.search(&query("BBR Demodisk 19")).is_err());
    assert!(scene.entry(5).is_err());
}

#[test]
fn an_entry_has_its_party_groups_screenshot_and_files() {
    let dir = folder("entry");
    let scene = Scene::with_web(dir.join("data"), recorded(&dir));
    let entry = scene.entry(101).unwrap().unwrap();
    assert_eq!((entry.title.as_str(), entry.year, entry.genre.as_deref()), ("BBR Demodisk 19", Some(1989), Some("Demo")));
    assert_eq!(entry.machine.as_deref(), Some("Amiga OCS/ECS"));
    assert_eq!(entry.authors.len(), 1);
    assert_eq!(entry.authors[0].label.name, "Byte Brigade");
    assert_eq!((entry.releases[0].month, entry.releases[0].day), (Some(6), Some(1)));
    let party = entry.notes.iter().find(|n| n.kind == "Party").unwrap();
    assert_eq!(party.text, "The Party 1989: amiga demo, place 3");
    let program = entry.downloads.iter().find(|d| d.name == "demodisk19.zip").unwrap();
    assert!(program.fetchable);
    assert_eq!(program.url.as_deref(), Some("https://files.scene.org/get/demos/groups/bbr/demodisk19.zip"));
    assert_eq!(program.kind, FileKind::Disk, "an Amiga production's archive is run on the Amiga");
    let elsewhere = entry.downloads.iter().find(|d| d.link == "http://example.org/elsewhere.adf").unwrap();
    assert!(!elsewhere.fetchable && elsewhere.refused.is_some(), "only scene.org's files are fetched");
    let shot = entry.screen().unwrap();
    assert_eq!(shot.name, "00000101.gif");
    assert!(shot.fetchable);
    assert_eq!(entry.programs().len(), 1);
}

#[test]
fn a_production_pouet_hasnt_is_no_entry() {
    let dir = folder("nobody");
    let scene = Scene::with_web(dir.join("data"), canned(&dir, &[(&prod_url(5), br#"{"error": true}"#.to_vec())]));
    assert_eq!(scene.entry(5).unwrap(), None);
}

#[test]
fn a_group_lists_its_productions_for_machines_limoniter_knows() {
    let dir = folder("group");
    let scene = Scene::with_web(dir.join("data"), recorded(&dir));
    let label = scene.label(297).unwrap().unwrap();
    assert_eq!(label.name, "Byte Brigade");
    assert_eq!(label.works.iter().map(|w| w.title.as_str()).collect::<Vec<_>>(), vec!["BBR Demodisk 19"]);
}

#[test]
fn scene_org_addresses_are_told_from_others() {
    assert_eq!(scene_path("https://files.scene.org/view/demos/a/b.zip").as_deref(), Some("demos/a/b.zip"));
    assert_eq!(scene_path("https://files.scene.org/get/demos/a/b.zip?x=1").as_deref(), Some("demos/a/b.zip"));
    assert_eq!(scene_path("https://files.scene.org/browse/demos/a/"), None);
    assert_eq!(scene_path("https://files.scene.org/view/demos/a/"), None);
    assert_eq!(scene_path("https://example.org/view/demos/a/b.zip"), None);
    assert_eq!(scene_path("https://files.scene.org.evil.example/view/x.zip"), None);
    assert_eq!(encode("a b&c"), "a%20b%26c");
    assert_eq!(resolve_url("https://files.scene.org/view/x.zip"), "https://files.scene.org/api/resolve/?url=https%3A%2F%2Ffiles.scene.org%2Fview%2Fx.zip&full=1");
}

fn program_of(scene: &Scene) -> Download {
    scene.entry(101).unwrap().unwrap().downloads.into_iter().find(|d| d.name == "demodisk19.zip").unwrap()
}

#[test]
fn a_file_is_fetched_into_the_cache_and_unpacked_with_its_folders() {
    let dir = folder("fetch");
    let get = "https://files.scene.org/get/demos/groups/bbr/demodisk19.zip";
    let zip = crate::geo_shp::zip_write(&[("readme.txt".to_string(), b"hello".to_vec()), ("demo.adf".to_string(), vec![7u8; 2000]), ("data/music.mod".to_string(), vec![1u8; 100]), ("../evil.txt".to_string(), b"x".to_vec())]);
    let web = canned(&dir, &[(&search_url("BBR Demodisk 19"), SEARCH.as_bytes().to_vec()), (&prod_url(101), PROD.as_bytes().to_vec()), (&resolve_url("https://files.scene.org/view/demos/groups/bbr/demodisk19.zip"), resolved(zip.len() as u64).into_bytes()), (get, zip)]);
    let data = dir.join("data");
    let scene = Scene::with_web(data.clone(), web.clone());
    let program = program_of(&scene);
    let path = scene.fetch_file(&program, &Progress::default()).unwrap();
    assert_eq!(path.file_name().unwrap(), "demo.adf", "the disk image is the one to open");
    assert_eq!(std::fs::read(&path).unwrap().len(), 2000);
    let root = path.parent().unwrap();
    assert_eq!(std::fs::read(root.join("readme.txt")).unwrap(), b"hello");
    assert_eq!(std::fs::read(root.join("data").join("music.mod")).unwrap().len(), 100);
    assert!(path.starts_with(&data), "everything stays inside the cache");
    assert!(!data.join("files").join("101").join("evil.txt").exists() && !data.join("files").join("evil.txt").exists());
    // Asked again, it is already here: no request at all.
    let before = web.asked.lock().unwrap().len();
    assert_eq!(scene.fetch_file(&program, &Progress::default()).unwrap(), path);
    assert_eq!(web.asked.lock().unwrap().len(), before);
    // The screenshot is fetched into the cache too.
    let entry = scene.entry(101).unwrap().unwrap();
    assert!(scene.fetch_file(entry.screen().unwrap(), &Progress::default()).is_err(), "nothing was recorded for it");
}

#[test]
fn a_screenshot_is_fetched_once() {
    let dir = folder("shot");
    let shot = "https://content.pouet.net/files/screenshots/00000/00000101.gif";
    let web = canned(&dir, &[(&prod_url(101), PROD.as_bytes().to_vec()), (shot, b"GIF89a....".to_vec())]);
    let scene = Scene::with_web(dir.join("data"), web.clone());
    let entry = scene.entry(101).unwrap().unwrap();
    let path = scene.fetch_file(entry.screen().unwrap(), &Progress::default()).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"GIF89a....");
    scene.fetch_file(entry.screen().unwrap(), &Progress::default()).unwrap();
    assert_eq!(web.asked.lock().unwrap().iter().filter(|a| a.as_str() == shot).count(), 1);
}

#[test]
fn a_plain_file_is_kept_as_it_is() {
    let dir = folder("plain");
    let get = "https://files.scene.org/get/music/disks/tune.sid";
    let web = canned(&dir, &[(&resolve_url("https://files.scene.org/view/music/disks/tune.sid"), resolved(5).into_bytes()), (get, b"PSID1".to_vec())]);
    let scene = Scene::with_web(dir.join("data"), web);
    let mut download = entry_of(&parse_one(PROD.as_bytes()).unwrap().unwrap()).downloads.remove(0);
    download.url = Some(get.to_string());
    download.name = "tune.sid".to_string();
    let path = scene.fetch_file(&download, &Progress::default()).unwrap();
    assert_eq!(std::fs::read(path).unwrap(), b"PSID1");
}

#[test]
fn only_scene_org_and_pouet_pictures_are_ever_fetched() {
    let dir = folder("refuse");
    let web = canned(&dir, &[]);
    let scene = Scene::with_web(dir.join("data"), web.clone());
    let mut download = entry_of(&parse_one(PROD.as_bytes()).unwrap().unwrap()).downloads.remove(0);
    download.url = Some("https://evil.example/x.zip".to_string());
    assert!(scene.fetch_file(&download, &Progress::default()).is_err());
    let mut picture = download.clone();
    picture.kind = FileKind::RunningScreen;
    assert!(scene.fetch_file(&picture, &Progress::default()).is_err());
    let elsewhere = entry_of(&parse_one(PROD.as_bytes()).unwrap().unwrap()).downloads.into_iter().find(|d| !d.fetchable).unwrap();
    assert!(scene.fetch_file(&elsewhere, &Progress::default()).is_err());
    assert!(web.asked.lock().unwrap().is_empty(), "no request was made for any of them");
}

#[test]
fn a_file_scene_org_hasnt_or_that_is_too_big_is_refused() {
    let dir = folder("refused");
    let view = "https://files.scene.org/view/demos/groups/bbr/demodisk19.zip";
    let scene = Scene::with_web(dir.join("data"), canned(&dir, &[(&prod_url(101), PROD.as_bytes().to_vec()), (&resolve_url(view), br#"{"success": false, "error": true, "errorMsg": "Local file not found"}"#.to_vec())]));
    assert!(scene.fetch_file(&program_of(&scene), &Progress::default()).unwrap_err().contains("doesn't have"));
    let big = Scene::with_web(dir.join("data2"), canned(&dir, &[(&prod_url(101), PROD.as_bytes().to_vec()), (&resolve_url(view), resolved(MOST_FILE + 1).into_bytes())]));
    assert!(big.fetch_file(&program_of(&big), &Progress::default()).unwrap_err().contains("bigger"));
}

#[test]
fn the_first_file_to_open_is_a_disk_image_not_the_readme() {
    let files: Vec<PathBuf> = ["readme.txt", "a/b.mod", "demo.adf", "x.prg"].iter().map(PathBuf::from).collect();
    assert_eq!(main_file(&files).unwrap(), &PathBuf::from("demo.adf"));
    assert_eq!(main_file(&files[..2]).unwrap(), &PathBuf::from("a/b.mod"));
    assert_eq!(main_file(&[]), None);
}

#[test]
fn the_source_is_asked_only_on_request() {
    let dir = folder("request");
    let web = recorded(&dir);
    let scene: Arc<dyn Source> = Arc::new(Scene::with_web(dir.join("data"), web.clone()));
    let other = crate::catalogue_panel::tests::Fake::new("fake", "scene", vec![crate::catalogue_panel::tests::hit("fake", 1, "BBR Demodisk 19", 1989, false)]).shared();
    let q = query("BBR Demodisk 19");
    crate::catalogue::search(&[scene.clone(), other], &q).unwrap();
    assert!(web.asked.lock().unwrap().is_empty(), "along with others it is never asked");
    assert_eq!(crate::catalogue::search(&[scene], &q).unwrap()[0].id, 101, "chosen alone, it is");
}

#[test]
fn nothing_found_is_no_hits_and_words_and_groups_are_tried_when_the_phrase_finds_nothing() {
    let dir = folder("words");
    let nothing = br#"{"error": true}"#.to_vec();
    // Pouët says {"error": true} when nothing matches: no hits, not a failure (0.23's first preview said it couldn't search).
    let scene = Scene::with_web(dir.join("data"), canned(&dir, &[(&search_url("Nothing Like It"), nothing.clone()), (&search_url("nothing"), nothing.clone()), (&search_url("like"), nothing.clone())]));
    assert!(scene.search(&query("Nothing Like It")).unwrap().is_empty());
    // A phrase Pouët doesn't have as a title: its longest words are asked for alone, and what has every word (in the
    // title, a group's name or acronym) is kept.
    let dir = folder("words2");
    let web = canned(&dir, &[(&search_url("BBR Demodisk"), nothing.clone()), (&search_url("demodisk"), SEARCH.as_bytes().to_vec()), (&search_url("bbr"), SEARCH.as_bytes().to_vec()), (&group_url(297), GROUP.as_bytes().to_vec())]);
    let scene = Scene::with_web(dir.join("data"), web.clone());
    assert_eq!(scene.search(&query("BBR Demodisk")).unwrap().iter().map(|h| h.id).collect::<Vec<_>>(), vec![101]);
    // A group's name or acronym on its own: its productions from its own page too.
    let dir = folder("words3");
    let scene = Scene::with_web(dir.join("data"), canned(&dir, &[(&search_url("BBR"), SEARCH.as_bytes().to_vec()), (&group_url(297), GROUP.as_bytes().to_vec())]));
    let hits = scene.search(&query("BBR")).unwrap();
    assert!(hits.iter().any(|h| h.id == 101) && hits.iter().all(|h| h.machines.iter().all(|m| *m != "windows")), "{:?}", hits.iter().map(|h| (h.id, h.title.clone())).collect::<Vec<_>>());
}
