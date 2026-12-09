//! The locality search and outline fetching, against a little server of the tests' own on 127.0.0.1 answering as
//! mindat's polygon API does (shapes from wt/mindat-polygon-api.md). Nothing here touches the network.

use super::*;
use crate::mindat_web::tests::{moved, reply, serve};
use crate::mindat_web::HttpWeb;
use std::sync::atomic::{AtomicU64, Ordering};

const CORNWALL_PAGE: &str = r#"{"query":{"q":"cornwall"},"total":233,"offset":0,"limit":25,"more":true,"results":[{"id":840,"name":"Cornwall","path":"Cornwall, England, UK","bbox":[-6.44581,49.864637,-4.164944,50.931273],"geometry":"MultiPolygon","estimated":false,"bounds_only":false,"url":"https://www.mindat.org/loc-840.html","gjson":"https://www.mindat.org/gjson-840.html?format=feature"},{"id":12683,"name":"Kővágószőlős Uranium Mine","path":"Kővágószőlős Uranium Mine, Baranya, Hungary","bbox":[18.1,46.0,18.2,46.1],"geometry":"Polygon","estimated":true,"bounds_only":false,"url":"https://www.mindat.org/loc-12683.html","gjson":"https://www.mindat.org/gjson-12683.html?format=feature"}]}"#;

const TSUMEB: &str = r#"{"type":"FeatureCollection","bbox":[17.6,-19.3,17.8,-19.1],"features":[{"type":"Feature","id":43981,"properties":{"id":43981,"name":"Tsumeb","path":"Tsumeb, Oshikoto Region, Namibia","url":"https://www.mindat.org/loc-43981.html","estimated":false,"bounds_only":false,"source":"mindat","updated":"2026-12-01T10:00:00Z","attribution":"mindat.org"},"geometry":{"type":"Polygon","coordinates":[[[17.6,-19.3],[17.8,-19.3],[17.8,-19.1],[17.6,-19.1],[17.6,-19.3]]]}}]}"#;

fn web_at(address: &str) -> (Arc<dyn Web>, Server) {
    (Arc::new(HttpWeb), Server { host: address.trim_start_matches("http://").to_string(), base: address.to_string() })
}

fn folder(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-mindat-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn locality(id: u64, gjson: &str) -> Locality {
    Locality { gjson: gjson.to_string(), name: "Somewhere".into(), path: "Somewhere, Shire, UK".into(), ..Locality::numbered(id) }
}

/// Waits (a little) for a finder's thread.
fn settle(finder: &mut Finder, until: impl Fn(&Finder) -> bool) {
    for _ in 0..500 {
        finder.tick(Instant::now());
        if until(finder) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("nothing came");
}

#[test]
fn a_name_is_asked_as_q_and_a_number_as_an_id() {
    let live = Server::live();
    assert_eq!(search_url(&live, "  Corn   wall ", 0).as_deref(), Some("https://www.mindat.org/loc_polygon_search.php?q=Corn%20wall&limit=25&offset=0"));
    assert_eq!(search_url(&live, "43981", 25).as_deref(), Some("https://www.mindat.org/loc_polygon_search.php?id=43981&limit=25&offset=25"));
    assert_eq!(search_url(&live, "K\u{151}", 0).as_deref(), Some("https://www.mindat.org/loc_polygon_search.php?q=K%C5%91&limit=25&offset=0"), "two characters, not two bytes");
    assert_eq!(search_url(&live, "C", 0), None, "too short");
    assert_eq!(search_url(&live, "  ", 0), None);
    assert_eq!(asked("7"), Some(Asked::Id(7)), "a number is an id however short");
    assert_eq!(asked("0"), None);
}

#[test]
fn a_page_of_results_is_read_with_its_paging() {
    let page = parse_page(&Answer { status: 200, body: CORNWALL_PAGE.as_bytes().to_vec(), url: String::new() }).unwrap();
    assert_eq!((page.total, page.offset, page.more), (233, 0, true));
    assert_eq!(page.results.len(), 2);
    let cornwall = &page.results[0];
    assert_eq!((cornwall.id, cornwall.name.as_str(), cornwall.path.as_str(), cornwall.geometry.as_str()), (840, "Cornwall", "Cornwall, England, UK", "MultiPolygon"));
    assert_eq!(cornwall.bbox, Some([-6.44581, 49.864637, -4.164944, 50.931273]));
    assert!(!cornwall.estimated);
    assert!(page.results[1].estimated);
    assert_eq!(page.results[1].name, "K\u{151}v\u{e1}g\u{f3}sz\u{151}l\u{151}s Uranium Mine");
    let short = parse_page(&Answer { status: 400, body: br#"{"error":"query_too_short"}"#.to_vec(), url: String::new() }).unwrap_err();
    assert!(short.contains("at least 2"), "{short}");
    assert!(parse_page(&Answer { status: 200, body: b"<html>Cloudflare</html>".to_vec(), url: String::new() }).is_err());
}

#[test]
fn an_outline_is_asked_for_with_format_feature_from_the_server_searched() {
    let live = Server::live();
    assert_eq!(export_url(&live, &locality(840, "https://www.mindat.org/gjson-840.html?format=feature")), "https://www.mindat.org/gjson-840.html?format=feature");
    assert_eq!(export_url(&live, &locality(840, "https://www.mindat.org/gjson-840.html")), "https://www.mindat.org/gjson-840.html?format=feature", "added if it isn't there");
    assert_eq!(export_url(&Server::test(), &locality(840, "https://www.mindat.org/gjson-840.html?format=feature")), "http://127.0.0.1:8123/gjson-840.html?format=feature", "the test server answers for itself");
    assert_eq!(export_url(&live, &locality(77, "https://evil.example/steal")), "https://www.mindat.org/gjson-77.html?format=feature", "only an outline's address is used");
    assert_eq!(export_url(&live, &locality(77, "")), "https://www.mindat.org/gjson-77.html?format=feature");
    assert_eq!(with_feature_format("https://x/gjson-1.html?a=b"), "https://x/gjson-1.html?a=b&format=feature");
    assert_eq!(id_in("http://h/gjson-5.html?format=feature"), Some(5));
}

#[test]
fn every_shape_of_outline_answer_is_read() {
    let asked = locality(43981, "");
    let answer = |status: u16, body: &str, url: &str| Answer { status, body: body.as_bytes().to_vec(), url: url.to_string() };
    // The Feature mindat now gives.
    let Ok(Fetched::Outline(found)) = parse_outline(&answer(200, TSUMEB, "https://www.mindat.org/gjson-43981.html?format=feature"), &asked) else { panic!() };
    assert_eq!((found.id, found.moved_from, found.feats.len()), (43981, None, 1));
    assert_eq!(found.feats[0].props.get("name").and_then(Value::as_str), Some("Tsumeb"));
    assert!(matches!(found.feats[0].geom, Some(G::Polygon(_))));
    // The old download live may still give: a bare geometry, given the properties the search knew.
    let bare = r#"{"type":"MultiPolygon","coordinates":[[[[0,0],[1,0],[1,1],[0,0]]]]}"#;
    let Ok(Fetched::Outline(old)) = parse_outline(&answer(200, bare, "https://www.mindat.org/gjson-43981.html?format=feature"), &asked) else { panic!() };
    let props = &old.feats[0].props;
    assert_eq!(props.get("name").and_then(Value::as_str), Some("Somewhere"));
    assert_eq!(props.get("attribution").and_then(Value::as_str), Some("mindat.org"));
    assert_eq!(old.feats[0].id, Some(Value::from(43981)));
    // An empty 200 from the old download means no outline, as does a Feature without a geometry.
    assert!(matches!(parse_outline(&answer(200, "", ""), &asked), Ok(Fetched::NoOutline(_))));
    assert!(matches!(parse_outline(&answer(200, "  \n", ""), &asked), Ok(Fetched::NoOutline(_))));
    assert!(matches!(parse_outline(&answer(200, r#"{"type":"Feature","properties":{},"geometry":null}"#, ""), &asked), Ok(Fetched::NoOutline(_))));
    // 404 no_polygon, in mindat's words; an empty 404 (the old download) in ours.
    let Ok(Fetched::NoOutline(said)) = parse_outline(&answer(404, r#"{"error":"no_polygon","id":3337,"message":"Mt Graham has no polygon."}"#, ""), &asked) else { panic!() };
    assert_eq!(said, "Mt Graham has no polygon.");
    let Ok(Fetched::NoOutline(said)) = parse_outline(&answer(404, "", ""), &asked) else { panic!() };
    assert!(said.contains("no outline for Somewhere"), "{said}");
    // 400 bad id, and anything else.
    assert!(parse_outline(&answer(400, r#"{"error":"bad_id"}"#, ""), &asked).unwrap_err().contains("number"));
    assert!(parse_outline(&answer(503, "", ""), &asked).unwrap_err().contains("503"));
    assert!(parse_outline(&answer(200, "not json", ""), &asked).is_err());
    // A merged locality: the answer came from another number.
    let Ok(Fetched::Outline(merged)) = parse_outline(&answer(200, TSUMEB, "https://www.mindat.org/gjson-5.html?format=feature"), &locality(13223, "")) else { panic!() };
    assert_eq!((merged.id, merged.moved_from), (5, Some(13223)));
    assert!(notes(&merged, &locality(13223, ""))[0].contains("13223"));
}

#[test]
fn typing_waits_300_ms_and_two_characters_before_searching() {
    let t = Instant::now();
    let mut wait = Debounce::default();
    wait.typed("co", t);
    wait.typed("cor", t + Duration::from_millis(200));
    assert_eq!(wait.due(t + Duration::from_millis(400)), None, "still typing 200 ms ago");
    assert_eq!(wait.due(t + Duration::from_millis(500)).as_deref(), Some("cor"));
    assert_eq!(wait.due(t + Duration::from_secs(5)), None, "once only");

    let (address, seen) = serve(|_| reply("200 OK", "application/json", CORNWALL_PAGE));
    let (web, server) = web_at(&address);
    let mut finder = Finder::new(web, server, None);
    finder.query = "c".into();
    finder.typed(t);
    assert_eq!(finder.status(), &Status::TooShort);
    finder.tick(t + Duration::from_secs(1));
    assert_eq!(finder.requests, 0, "one letter is never searched");
    finder.query = "co".into();
    finder.typed(t);
    finder.tick(t + Duration::from_millis(100));
    assert_eq!(finder.requests, 0, "not until typing has stopped");
    finder.query = "cornwall".into();
    finder.typed(t + Duration::from_millis(150));
    finder.tick(t + Duration::from_millis(400));
    assert_eq!(finder.requests, 0);
    finder.tick(t + Duration::from_millis(460));
    assert_eq!(finder.requests, 1, "one search, for what was typed last");
    settle(&mut finder, |f| matches!(f.status(), Status::Found { .. }));
    let Status::Found { text, page } = finder.status().clone() else { panic!() };
    assert_eq!((text.as_str(), page.results.len()), ("cornwall", 2));
    let asked = seen.lock().unwrap().clone();
    assert!(asked[0].starts_with("GET /loc_polygon_search.php?q=cornwall&limit=25&offset=0 "), "{}", asked[0]);
    // The next page, then the first again, which is remembered.
    finder.page(25);
    settle(&mut finder, |f| matches!(f.status(), Status::Found { .. }));
    assert!(seen.lock().unwrap()[1].contains("offset=25"));
    finder.page(0);
    assert!(matches!(finder.status(), Status::Found { .. }));
    assert_eq!(finder.requests, 2, "the first page came from memory");
}

#[test]
fn an_answer_to_an_older_search_is_dropped() {
    let (address, _) = serve(|asked| {
        if asked.contains("q=slow") {
            std::thread::sleep(Duration::from_millis(300));
        }
        reply("200 OK", "application/json", CORNWALL_PAGE)
    });
    let (web, server) = web_at(&address);
    let mut finder = Finder::new(web, server, None);
    finder.query = "slow".into();
    finder.search_now();
    finder.query = "s".into();
    finder.typed(Instant::now());
    std::thread::sleep(Duration::from_millis(600));
    finder.tick(Instant::now());
    assert_eq!(finder.status(), &Status::TooShort, "the slow answer came after the box changed");
}

#[test]
fn an_outline_is_fetched_with_progress_kept_for_a_day_and_a_merged_one_followed() {
    let big = TSUMEB.replace("\"source\":\"mindat\"", &format!("\"source\":\"{}\"", "x".repeat(200_000)));
    let body = big.clone();
    let (address, seen) = serve(move |asked| {
        if asked.starts_with("GET /gjson-13223.html?format=feature ") {
            moved("/gjson-5.html?format=feature")
        } else if asked.starts_with("GET /gjson-3337.html") {
            reply("404 Not Found", "application/json", r#"{"error":"no_polygon","id":3337,"message":"No polygon for this locality."}"#)
        } else {
            reply("200 OK", "application/geo+json; charset=utf-8", &body)
        }
    });
    let (web, server) = web_at(&address);
    let dir = folder("kept");
    let mut finder = Finder::new(web.clone(), server.clone(), Some(&dir));
    finder.fetch(locality(43981, &format!("{address}/gjson-43981.html?format=feature")), Purpose::NewMap);
    assert!(finder.fetching().is_some());
    settle(&mut finder, |f| f.fetching().is_none());
    let (got, purpose, result) = finder.take_fetched().unwrap();
    assert_eq!((got.id, purpose), (43981, Purpose::NewMap));
    assert!(matches!(result, Ok(Fetched::Outline(_))));
    // Asked again (even by a new finder, as after starting again), it comes from the disk.
    let mut again = Finder::new(web.clone(), server.clone(), Some(&dir));
    again.fetch(locality(43981, "https://www.mindat.org/gjson-43981.html?format=feature"), Purpose::AddHere);
    let (_, purpose, result) = again.take_fetched().expect("straight away");
    assert_eq!(purpose, Purpose::AddHere);
    assert!(matches!(result, Ok(Fetched::Outline(_))));
    assert_eq!((again.requests, seen.lock().unwrap().len()), (0, 1));
    // A day later it's fetched again.
    fn tomorrow() -> u64 {
        crate::geo_tiles::now_secs() + KEEP_SECS + 60
    }
    let mut later = Finder::with_clock(web.clone(), server.clone(), Some(&dir), tomorrow);
    later.fetch(locality(43981, ""), Purpose::NewMap);
    assert_eq!(later.requests, 1);
    settle(&mut later, |f| f.fetching().is_none());
    // A merged locality is followed to the one it's part of.
    let mut merged = Finder::new(web.clone(), server.clone(), None);
    merged.fetch(locality(13223, ""), Purpose::NewMap);
    settle(&mut merged, |f| f.fetching().is_none());
    let (_, _, result) = merged.take_fetched().unwrap();
    let Ok(Fetched::Outline(outline)) = result else { panic!() };
    assert_eq!((outline.id, outline.moved_from), (5, Some(13223)));
    // No outline, said in words.
    merged.fetch(locality(3337, ""), Purpose::NewMap);
    settle(&mut merged, |f| f.fetching().is_none());
    let (_, _, result) = merged.take_fetched().unwrap();
    assert_eq!(result, Ok(Fetched::NoOutline("No polygon for this locality.".into())));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A server that answers slowly, a piece at a time, so progress can be seen moving.
struct Trickle {
    asked: AtomicU64,
}

impl Web for Trickle {
    fn get(&self, _: &str, progress: Option<&Progress>) -> Result<Answer, String> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        let p = progress.expect("progress is asked for");
        p.total.store(2_200_000, Ordering::Relaxed);
        p.got.store(1_100_000, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(200));
        Ok(Answer { status: 200, body: TSUMEB.as_bytes().to_vec(), url: "https://www.mindat.org/gjson-840.html?format=feature".into() })
    }
    fn post(&self, _: &str, _: &str, _: &[u8]) -> Result<Answer, String> {
        Err("no".into())
    }
}

#[test]
fn progress_shows_while_a_big_outline_comes() {
    let web = Arc::new(Trickle { asked: AtomicU64::new(0) });
    let mut finder = Finder::new(web.clone(), Server::live(), None);
    finder.fetch(locality(840, ""), Purpose::NewMap);
    let mut seen = None;
    for _ in 0..100 {
        if let Some((_, (got, Some(total)))) = finder.fetching() {
            seen = Some((got, total));
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(seen, Some((1_100_000, 2_200_000)));
    settle(&mut finder, |f| f.fetching().is_none());
    assert_eq!(web.asked.load(Ordering::Relaxed), 1);
}

#[test]
fn a_map_from_mindat_is_known_by_its_attribution_and_names_are_made_safe() {
    assert!(from_mindat(&[("attribution".into(), "mindat.org".into())]));
    assert!(from_mindat(&[("attribution".into(), "\"mindat.org\"".into())]));
    assert!(!from_mindat(&[("attribution".into(), "OpenStreetMap".into())]));
    assert_eq!(file_name("A/B: C?"), "A_B_ C_");
    assert_eq!(file_name(".."), "mindat");
}

/// By hand only, against mindat's test server on this computer (http://127.0.0.1:8123), never in a normal run:
/// cargo test --release --offline mindat::tests::by_hand -- --ignored --nocapture
#[test]
#[ignore = "talks to mindat's test server on 127.0.0.1:8123"]
fn by_hand_against_the_test_server() {
    let web: Arc<dyn Web> = Arc::new(HttpWeb);
    let mut finder = Finder::new(web.clone(), Server::test(), None);
    for text in ["tsumeb", "cornwall", "K\u{151}v\u{e1}g\u{f3}", "43981"] {
        finder.query = text.into();
        finder.search_now();
        settle(&mut finder, |f| !matches!(f.status(), Status::Searching));
        match finder.status() {
            Status::Found { page, .. } => println!("{text}: {} of {}, first {:?}", page.results.len(), page.total, page.results.first().map(|l| (&l.name, &l.path, &l.geometry, l.estimated, &l.gjson))),
            other => println!("{text}: {other:?}"),
        }
    }
    for id in [43981, 840, 12683, 1422, 3337, 13223] {
        let started = Instant::now();
        finder.fetch(Locality::numbered(id), Purpose::NewMap);
        settle(&mut finder, |f| f.fetching().is_none());
        let (_, _, result) = finder.take_fetched().unwrap();
        let took = started.elapsed();
        match result {
            Ok(Fetched::Outline(o)) => {
                let text = crate::geo_formats::collection_text(&o.feats);
                let read = Instant::now();
                let geo = crate::geojson::parse(&text);
                println!("{id}: outline of {} (moved from {:?}), {} features, {} positions, {} KB as text, fetched in {took:?}, read in {:?}", o.id, o.moved_from, o.feats.len(), geo.points, text.len() / 1024, read.elapsed());
            }
            other => println!("{id}: {other:?} in {took:?}"),
        }
    }
}
