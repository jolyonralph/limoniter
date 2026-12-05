use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

const BERLIN: &str = r#"[
 {"place_id": 1, "lat": "52.5170365", "lon": "13.3888599", "category": "boundary", "type": "administrative",
  "display_name": "Berlin, Germany", "boundingbox": ["52.3382448", "52.6755087", "13.0883450", "13.7611609"]},
 {"lat": "52.5", "lon": "13.4", "type": "city", "display_name": "Berlin, Connecticut"},
 {"lat": "nonsense", "lon": "1", "display_name": "bad"},
 {"lat": "95", "lon": "1", "display_name": "off the pole"}
]"#;

struct Fake {
    urls: Mutex<Vec<(String, String)>>,
    body: String,
    count: AtomicUsize,
}

impl Fake {
    fn new(body: &str) -> Arc<Fake> {
        Arc::new(Fake { urls: Mutex::new(Vec::new()), body: body.to_string(), count: AtomicUsize::new(0) })
    }
}

impl Fetch for Fake {
    fn get(&self, url: &str, user_agent: &str, _: Option<&str>) -> Result<Reply, String> {
        self.count.fetch_add(1, Ordering::SeqCst);
        self.urls.lock().unwrap().push((url.to_string(), user_agent.to_string()));
        Ok(Reply::Tile { bytes: self.body.clone().into_bytes(), cache_control: None, etag: None })
    }
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-search-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn settle(s: &mut Searcher, now: Instant) {
    for _ in 0..500 {
        s.tick(now);
        if !s.busy() {
            return;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    panic!("the search never finished");
}

#[test]
fn the_address_is_made_safe_and_the_same_for_the_same_search() {
    assert_eq!(search_url("  Mont  Blanc "), "https://nominatim.openstreetmap.org/search?q=mont+blanc&format=jsonv2&limit=8");
    assert_eq!(search_url("Z\u{FC}rich & more?"), "https://nominatim.openstreetmap.org/search?q=z%C3%BCrich+%26+more%3F&format=jsonv2&limit=8");
    assert_eq!(normalise("Paris,  FRANCE"), normalise("paris, france"));
}

#[test]
fn an_answer_is_read_into_places_with_bad_ones_dropped() {
    let places = parse_results(BERLIN).unwrap();
    assert_eq!(places.len(), 2);
    assert_eq!(places[0].name, "Berlin, Germany");
    assert_eq!((places[0].lat, places[0].lon), (52.517_036_5, 13.388_859_9));
    // West, south, east, north from Nominatim's south, north, west, east.
    assert_eq!(places[0].bbox, Some([13.088_345, 52.338_244_8, 13.761_160_9, 52.675_508_7]));
    assert_eq!(places[0].kind, "administrative");
    assert_eq!((places[1].kind.as_str(), places[1].bbox), ("city", None));
    assert_eq!(parse_results("[]").unwrap(), Vec::new());
    assert!(parse_results(r#"{"error": {"message": "Bad"}}"#).is_err());
    assert!(parse_results("<html>busy</html>").is_err());
    let many = format!("[{}]", (0..20).map(|i| format!(r#"{{"lat": {i}, "lon": 1, "display_name": "p{i}"}}"#)).collect::<Vec<_>>().join(","));
    assert_eq!(parse_results(&many).unwrap().len(), MOST_PLACES);
}

#[test]
fn one_request_a_second_at_most() {
    let mut t = Throttle::default();
    let start = Instant::now();
    assert_eq!(t.wait(start), Duration::ZERO);
    t.used(start);
    assert_eq!(t.wait(start), GAP);
    assert_eq!(t.wait(start + Duration::from_millis(400)), Duration::from_millis(600));
    assert_eq!(t.wait(start + GAP), Duration::ZERO);
}

#[test]
fn a_search_goes_with_the_user_agent_and_a_second_one_waits_its_turn() {
    let dir = folder("rate");
    let fake = Fake::new(BERLIN);
    let mut s = Searcher::with_clock(fake.clone(), &dir, || 1000);
    let t0 = Instant::now();
    s.search("Berlin");
    settle(&mut s, t0);
    assert!(matches!(s.status(), Status::Found { places, .. } if places.len() == 2));
    let (url, agent) = fake.urls.lock().unwrap()[0].clone();
    assert!(url.contains("q=berlin") && url.starts_with("https://nominatim.openstreetmap.org/"));
    assert_eq!(agent, USER_AGENT);
    assert!(agent.contains("Limoniter") && agent.contains(env!("CARGO_PKG_VERSION")) && agent.contains("https://limoniter.com") && !agent.contains('@'));
    // Another search straight away is held back, and says so; of two typed meanwhile, only the later goes.
    s.search("Rome");
    s.tick(t0 + Duration::from_millis(100));
    assert!(matches!(s.status(), Status::Queued(w) if *w > Duration::from_millis(800)));
    s.search("Paris");
    s.tick(t0 + Duration::from_millis(500));
    assert_eq!(fake.count.load(Ordering::SeqCst), 1);
    settle(&mut s, t0 + GAP + Duration::from_millis(10));
    assert_eq!(fake.count.load(Ordering::SeqCst), 2);
    assert!(fake.urls.lock().unwrap()[1].0.contains("q=paris"));
    assert!(matches!(s.status(), Status::Found { query, .. } if query == "Paris"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_search_made_before_is_answered_from_memory_and_then_from_disk_without_a_request() {
    let dir = folder("cache");
    let fake = Fake::new(BERLIN);
    let t0 = Instant::now();
    let mut s = Searcher::with_clock(fake.clone(), &dir, || 1000);
    s.search("Berlin");
    settle(&mut s, t0);
    // The same search, typed differently, at once: no wait, no request.
    s.search("  BERLIN ");
    s.tick(t0);
    assert!(matches!(s.status(), Status::Found { .. }));
    assert_eq!(fake.count.load(Ordering::SeqCst), 1);
    // A new session (nothing in memory) finds it on disk while it's fresh...
    let mut later = Searcher::with_clock(fake.clone(), &dir, || 1000 + KEEP_SECS - 1);
    later.search("berlin");
    later.tick(t0);
    assert!(matches!(later.status(), Status::Found { places, .. } if places.len() == 2));
    assert_eq!(fake.count.load(Ordering::SeqCst), 1);
    // ...and asks again once it's a week old.
    let mut old = Searcher::with_clock(fake.clone(), &dir, || 1000 + KEEP_SECS + 1);
    old.search("berlin");
    settle(&mut old, t0);
    assert_eq!(fake.count.load(Ordering::SeqCst), 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn failures_and_empty_searches_are_said_and_not_repeated() {
    struct Down;
    impl Fetch for Down {
        fn get(&self, _: &str, _: &str, _: Option<&str>) -> Result<Reply, String> {
            Err("offline".into())
        }
    }
    let dir = folder("fail");
    let mut s = Searcher::with_clock(Arc::new(Down), &dir, || 5);
    s.search("   ");
    assert_eq!(*s.status(), Status::Idle);
    s.search("Berlin");
    settle(&mut s, Instant::now());
    assert_eq!(*s.status(), Status::Failed("offline".into()));
    assert!(!s.busy());
    let _ = std::fs::remove_dir_all(dir);
}
