use super::*;
use std::sync::Mutex;

/// A museum made in the test: records what was asked and answers from a table.
struct Fake {
    posts: Mutex<Vec<String>>,
    gets: Mutex<Vec<(String, String)>>,
    wsz: Vec<u8>,
}

impl Fetch for Fake {
    fn post(&self, url: &str, body: &str, _ua: &str) -> Result<Vec<u8>, String> {
        assert_eq!(url, GRAPHQL);
        self.posts.lock().unwrap().push(body.to_string());
        let op = serde_json::from_str::<Value>(body).unwrap()["operationName"].as_str().unwrap().to_string();
        let a = "a".repeat(32);
        let b = "b".repeat(32);
        Ok(match op.as_str() {
            "MuseumPage" => json!({"data": {"skins": {"count": 3, "nodes": [{"md5": a, "filename": "Calm.wsz", "nsfw": false}, {"md5": b, "filename": "Spicy.wsz", "nsfw": true}, {"md5": "short", "filename": "x", "nsfw": false}]}}}),
            "SearchQuery" => json!({"data": {"search_classic_skins": [{"filename": "Calm.wsz", "md5": a, "nsfw": false}, {"filename": "Spicy.wsz", "md5": b, "nsfw": true}]}}),
            _ => json!({"data": {"fetch_skin_by_md5": {"filename": "Calm.wsz", "download_url": "https://example.invalid/calm.wsz", "screenshot_url": screenshot_url(&a), "readme_text": "Made by hand.", "nsfw": false, "museum_url": museum_page(&a)}}}),
        }
        .to_string()
        .into_bytes())
    }

    fn get(&self, url: &str, ua: &str, _most: usize) -> Result<Vec<u8>, String> {
        self.gets.lock().unwrap().push((url.to_string(), ua.to_string()));
        if url.ends_with(".png") { Ok(Demo.get(url, ua, 0).unwrap_or_else(|_| b"\x89PNG".to_vec())) } else { Ok(self.wsz.clone()) }
    }
}

fn fake(wsz: Vec<u8>) -> (Arc<Fake>, Museum) {
    let f = Arc::new(Fake { posts: Mutex::new(Vec::new()), gets: Mutex::new(Vec::new()), wsz });
    let m = Museum { fetch: f.clone(), cache: Cache::default() };
    (f, m)
}

/// A zip with stored files, enough for `main.bmp` to be found.
fn zip_of(names: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for name in names {
        let offset = out.len() as u32;
        let crc = 0u32;
        out.extend(b"PK\x03\x04");
        out.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend(crc.to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.extend((name.len() as u16).to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out.extend(name.as_bytes());
        central.extend(b"PK\x01\x02");
        central.extend([20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        central.extend(crc.to_le_bytes());
        central.extend(0u32.to_le_bytes());
        central.extend(0u32.to_le_bytes());
        central.extend((name.len() as u16).to_le_bytes());
        central.extend([0u8; 12]);
        central.extend(offset.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let start = out.len() as u32;
    out.extend(&central);
    out.extend(b"PK\x05\x06");
    out.extend([0u8; 4]);
    out.extend((names.len() as u16).to_le_bytes());
    out.extend((names.len() as u16).to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

#[test]
fn the_requests_are_the_ones_the_museums_page_sends() {
    let page: Value = serde_json::from_str(&page_request(40, 40)).unwrap();
    assert_eq!(page["operationName"], "MuseumPage");
    assert_eq!(page["variables"], json!({"offset": 40, "first": 40}));
    assert!(page["query"].as_str().unwrap().contains("skins(offset: $offset, first: $first, sort: MUSEUM)"));
    assert!(page["query"].as_str().unwrap().contains("filename(normalize_extension: true) nsfw"));
    let search: Value = serde_json::from_str(&search_request("  Lemon   DROP ")).unwrap();
    assert_eq!(search["variables"], json!({"query": "lemon drop"}));
    assert!(search["query"].as_str().unwrap().contains("search_classic_skins(query: $query, first: 500)"));
    let skin: Value = serde_json::from_str(&skin_request(&"c".repeat(32))).unwrap();
    assert!(skin["query"].as_str().unwrap().contains("fetch_skin_by_md5(md5: $md5)"));
    assert_eq!(skin["variables"]["md5"], "c".repeat(32));
    assert_eq!(screenshot_url("abc"), "https://r2.webampskins.org/screenshots/abc.png");
}

#[test]
fn answers_are_read_and_bad_ones_refused() {
    let (_, m) = fake(Vec::new());
    let page = m.page(0, 0).unwrap();
    assert_eq!(page.count, 3);
    assert_eq!(page.skins.len(), 2, "the one with a bad md5 is dropped");
    assert_eq!(page.skins[0], SkinRef { md5: "a".repeat(32), name: "Calm".into(), nsfw: false });
    assert!(page.skins[1].nsfw);
    assert_eq!(m.search("calm", 0).unwrap().len(), 2);
    let d = m.detail(&"a".repeat(32), 0).unwrap();
    assert_eq!((d.filename.as_str(), d.readme.as_str()), ("Calm.wsz", "Made by hand."));
    assert!(m.detail("../etc", 0).is_err());
    assert!(parse_page(b"not json").is_err());
    assert!(parse_page(br#"{"errors":[{"message":"nope"}]}"#).unwrap_err().contains("nope"));
    assert!(parse_detail(br#"{"data":{"fetch_skin_by_md5":null}}"#).is_err());
}

#[test]
fn the_three_way_nsfw_choice_filters_pages_and_searches_alike() {
    let (_, m) = fake(Vec::new());
    let page = m.page(0, 0).unwrap().skins;
    let found = m.search("x", 0).unwrap();
    for list in [page, found] {
        let (no, hidden) = Nsfw::No.filter(list.clone());
        assert_eq!((no.len(), hidden), (1, 1));
        assert!(!no[0].nsfw);
        let (all, hidden) = Nsfw::Allowed.filter(list.clone());
        assert_eq!((all.len(), hidden), (2, 0));
        let (only, hidden) = Nsfw::Only.filter(list);
        assert_eq!((only.len(), hidden), (1, 1));
        assert!(only[0].nsfw);
    }
    assert_eq!(Nsfw::default(), Nsfw::No);
    for n in Nsfw::ALL {
        assert_eq!(Nsfw::from_id(n.id()), n);
    }
    assert_eq!(Nsfw::from_id("junk"), Nsfw::No);
}

#[test]
fn the_cache_has_keys_and_ageing() {
    assert_eq!(Cache::key("search", "Lemon  Drop"), Cache::key("search", "lemon drop"));
    assert_ne!(Cache::key("search", "a"), Cache::key("search", "b"));
    assert_eq!(Cache::key("page", "40"), "page-40.json");
    assert_eq!(Cache::key("shot", "../x/y"), "shot-xy.png");
    let dir = std::env::temp_dir().join(format!("limoniter-museum-cache-{}", std::process::id()));
    let cache = Cache { dir: Some(dir.clone()) };
    cache.write("page-0.json", b"hello");
    let kept = std::fs::metadata(dir.join("page-0.json")).unwrap().modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    assert_eq!(cache.read("page-0.json", kept + KEEP_SECS - 5).as_deref(), Some(&b"hello"[..]));
    assert_eq!(cache.read("page-0.json", kept + KEEP_SECS + 5), None);
    assert_eq!(Cache::default().read("page-0.json", kept), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_cached_answer_is_not_asked_for_twice_and_every_request_names_limoniter() {
    let dir = std::env::temp_dir().join(format!("limoniter-museum-twice-{}", std::process::id()));
    let (f, mut m) = fake(Vec::new());
    m.cache = Cache { dir: Some(dir.clone()) };
    let now = now_secs();
    m.page(0, now).unwrap();
    m.page(0, now).unwrap();
    m.screenshot(&"a".repeat(32), now).unwrap();
    m.screenshot(&"a".repeat(32), now).unwrap();
    assert_eq!(f.posts.lock().unwrap().len(), 1);
    let gets = f.gets.lock().unwrap();
    assert_eq!(gets.len(), 1);
    assert!(gets[0].1.starts_with("Limoniter/") && gets[0].1.contains("https://limoniter.com"));
    assert!(USER_AGENT.contains(env!("CARGO_PKG_VERSION")));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_downloaded_skin_is_checked() {
    let good = zip_of(&["main.bmp", "cbuttons.bmp"]);
    assert!(check_wsz(&good).is_ok());
    assert!(check_wsz(&zip_of(&["Skin/MAIN.BMP"])).is_ok());
    assert!(check_wsz(&zip_of(&["readme.txt"])).unwrap_err().contains("main.bmp"));
    assert!(check_wsz(b"<html>not a skin</html>").is_err());
    assert!(check_wsz(&vec![b'P'; MOST_WSZ + 1]).unwrap_err().contains("2 MB"));
    let (f, m) = fake(good);
    let (name, bytes) = m.download(&"a".repeat(32), 0).unwrap();
    assert!(name.starts_with("Calm-aaaaaaaa") && name.ends_with(".wsz"));
    assert!(!bytes.is_empty());
    assert_eq!(f.gets.lock().unwrap()[0].0, "https://example.invalid/calm.wsz");
    let (_, bad) = fake(b"junk".to_vec());
    assert!(bad.download(&"a".repeat(32), 0).is_err());
    let odd = file_name("../../etc/passwd", "ABCDEF0123456789");
    assert!(!odd.contains('/') && !odd.starts_with('.') && odd.ends_with("-ABCDEF01.wsz"), "{odd}");
}

#[test]
fn the_demo_museum_answers_like_the_real_one() {
    let m = Museum { fetch: Arc::new(Demo), cache: Cache::default() };
    let p = m.page(0, 0).unwrap();
    assert_eq!((p.count, p.skins.len()), (60, PAGE));
    assert_eq!(m.page(40, 0).unwrap().skins.len(), 20);
    assert!(m.search("lemon", 0).unwrap().iter().all(|s| s.name.to_lowercase().contains("lemon")));
    assert!(m.screenshot(&p.skins[0].md5, 0).unwrap().starts_with(b"\x89PNG"));
    assert!(m.detail(&p.skins[0].md5, 0).unwrap().readme.contains("made-up"));
}
