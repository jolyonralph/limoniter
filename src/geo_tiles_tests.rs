use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fake {
    calls: Mutex<Vec<(String, String, Option<String>)>>,
    reply: Mutex<Result<Reply, String>>,
    count: AtomicUsize,
}

impl Fake {
    fn new(reply: Result<Reply, String>) -> Arc<Fake> {
        Arc::new(Fake { calls: Mutex::new(Vec::new()), reply: Mutex::new(reply), count: AtomicUsize::new(0) })
    }
}

impl Fetch for Fake {
    fn get(&self, url: &str, user_agent: &str, etag: Option<&str>) -> Result<Reply, String> {
        self.count.fetch_add(1, Ordering::SeqCst);
        self.calls.lock().unwrap().push((url.to_string(), user_agent.to_string(), etag.map(str::to_string)));
        self.reply.lock().unwrap().clone()
    }
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-tiles-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn wait_idle(loader: &Loader) {
    for _ in 0..500 {
        if Loader::lock(&loader.shared).inflight.is_empty() {
            return;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    panic!("the loader never finished");
}

const T: TileKey = TileKey { layer: "osm", id: TileId { z: 3, x: 4, y: 2 } };
const URL: &str = "https://tile.example.test/3/4/2.png";

#[test]
fn user_agent_names_the_program_version_and_site_and_nothing_personal() {
    assert!(USER_AGENT.starts_with("Limoniter/"));
    assert!(USER_AGENT.contains(env!("CARGO_PKG_VERSION")));
    assert!(USER_AGENT.contains("https://limoniter.com"));
}

#[test]
fn tiles_are_kept_at_least_seven_days() {
    assert_eq!(expiry(1000, None), 1000 + MIN_KEEP_SECS);
    assert_eq!(expiry(1000, Some("max-age=60")), 1000 + MIN_KEEP_SECS);
    assert_eq!(expiry(1000, Some("public, max-age=2592000")), 1000 + 2_592_000);
    assert_eq!(expiry(1000, Some("no-cache")), 1000 + MIN_KEEP_SECS);
}

#[test]
fn only_tiles_on_screen_are_wanted() {
    // The whole world at zoom 0 in a 256-pixel square: one tile.
    assert_eq!(visible_tiles(0.0, [0.5, 0.5], 256.0, 256.0, 19, None), vec![TileId { z: 0, x: 0, y: 0 }]);
    // At zoom 3, a 600 x 400 view centred in the middle: a handful, none from another zoom.
    let tiles = visible_tiles(3.0, [0.5, 0.5], 600.0, 400.0, 19, None);
    assert!(tiles.len() <= 12 && tiles.len() >= 4, "{}", tiles.len());
    assert!(tiles.iter().all(|t| t.z == 3 && t.x < 8 && t.y < 8));
    // Fractional zoom uses the tiles below, no more of them than the view needs.
    let tiles = visible_tiles(3.9, [0.5, 0.5], 600.0, 400.0, 19, None);
    assert!(tiles.iter().all(|t| t.z == 3));
    // Never more than a screenful, whatever the size.
    assert!(visible_tiles(10.0, [0.5, 0.5], 100_000.0, 100_000.0, 19, None).len() <= 64);
    // Off the top of the world has no tiles.
    assert!(visible_tiles(5.0, [0.5, -3.0], 600.0, 400.0, 19, None).is_empty());
}

#[test]
fn a_missing_tile_is_fetched_with_the_user_agent_and_kept() {
    let dir = folder("fetch");
    let fake = Fake::new(Ok(Reply::Tile { bytes: vec![1, 2, 3], cache_control: Some("max-age=100".into()), etag: Some("\"abc\"".into()) }));
    let loader = Loader::with_clock(fake.clone(), &dir, || 5000);
    loader.request(T, URL.to_string());
    wait_idle(&loader);
    assert_eq!(loader.take_ready(), vec![(T, vec![1, 2, 3])]);
    let calls = fake.calls.lock().unwrap().clone();
    assert_eq!(calls, vec![(URL.to_string(), USER_AGENT.to_string(), None)]);
    let cache = Cache { folder: dir.clone() };
    assert_eq!(cache.load(T, 5000 + 1000), Kept::Fresh(vec![1, 2, 3]));
    assert_eq!(cache.load(T, 5000 + MIN_KEEP_SECS + 1), Kept::Stale(vec![1, 2, 3], Some("\"abc\"".into())));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_fresh_tile_is_not_fetched_again() {
    let dir = folder("fresh");
    Cache { folder: dir.clone() }.store(T, &[9, 9], None, 10_000).unwrap();
    let fake = Fake::new(Err("must not be called".into()));
    let loader = Loader::with_clock(fake.clone(), &dir, || 5000);
    loader.request(T, URL.to_string());
    wait_idle(&loader);
    assert_eq!(loader.take_ready(), vec![(T, vec![9, 9])]);
    assert_eq!(fake.count.load(Ordering::SeqCst), 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_expired_tile_is_shown_and_asked_about_with_its_etag() {
    let dir = folder("stale");
    Cache { folder: dir.clone() }.store(T, &[7], Some("\"v1\""), 100).unwrap();
    let fake = Fake::new(Ok(Reply::NotModified { cache_control: None }));
    let loader = Loader::with_clock(fake.clone(), &dir, || 5000);
    loader.request(T, URL.to_string());
    wait_idle(&loader);
    assert_eq!(loader.take_ready(), vec![(T, vec![7])]);
    assert_eq!(fake.calls.lock().unwrap()[0].2.as_deref(), Some("\"v1\""));
    // The 304 renewed it for a week.
    assert_eq!(Cache { folder: dir.clone() }.load(T, 5000 + 100), Kept::Fresh(vec![7]));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn failures_are_left_alone_for_a_while_and_two_at_most_run() {
    let dir = folder("fail");
    let fake = Fake::new(Err("offline".into()));
    let loader = Loader::with_clock(fake.clone(), &dir, || 5000);
    loader.request(T, URL.to_string());
    wait_idle(&loader);
    assert!(loader.failed_lately(T));
    loader.request(T, URL.to_string());
    wait_idle(&loader);
    assert_eq!(fake.count.load(Ordering::SeqCst), 1);
    assert!(loader.take_ready().is_empty());
    // More than two at a time aren't started.
    {
        let mut s = Loader::lock(&loader.shared);
        s.inflight.insert(TileKey { layer: "osm", id: TileId { z: 1, x: 0, y: 0 } });
        s.inflight.insert(TileKey { layer: "osm", id: TileId { z: 1, x: 1, y: 0 } });
    }
    loader.request(TileKey { layer: "osm", id: TileId { z: 5, x: 1, y: 1 } }, URL.to_string());
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(fake.count.load(Ordering::SeqCst), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn png_tiles_decode() {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, 2, 1);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[255, 0, 0, 0, 255, 0]).unwrap();
    }
    assert_eq!(decode_png(&out), Some((2, 1, vec![255, 0, 0, 255, 0, 255, 0, 255])));
    assert!(decode_png(b"not a png").is_none());
}
