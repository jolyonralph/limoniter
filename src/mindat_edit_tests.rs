//! Edit with Limoniter: links, the boundary fetched and sent back, and each of mindat's answers, against a little
//! server of the tests' own on 127.0.0.1 (shapes from wt/mindat-edit-protocol.md). Nothing touches the network.

use super::*;
use crate::mindat_web::tests::{reply, serve};
use crate::mindat_web::{HttpWeb, Web};

const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef";

const GOT: &str = r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"handoff":true,"locality_id":43981,"name":"Tsumeb","path":"Tsumeb, Oshikoto Region, Namibia","url":"https://www.mindat.org/loc-43981.html","parent_id":43980,"version":0,"expires":"2026-12-09T03:11:53+00:00"},"geometry":{"type":"Polygon","coordinates":[[[17.6,-19.3],[17.8,-19.3],[17.8,-19.1],[17.6,-19.1],[17.6,-19.3]]]}}]}"#;

fn server_at(address: &str) -> Server {
    Server { host: address.trim_start_matches("http://").to_string(), base: address.to_string() }
}

#[test]
fn a_link_is_read_with_its_host_decoded() {
    let link = parse_link(&format!("limoniter://mindat-edit?host=www.mindat.org&token={TOKEN}")).unwrap();
    assert_eq!(link, Link { host: "www.mindat.org".into(), token: TOKEN.into() });
    let dev = parse_link(&format!("  <LIMONITER://mindat-edit/?token={TOKEN}&host=127.0.0.1%3A8123>  ")).unwrap();
    assert_eq!(dev.host, "127.0.0.1:8123", "the host is URL-encoded, and pasted links may be wrapped");
    assert!(is_link("limoniter://x") && is_link("Limoniter:x") && !is_link("limoniter") && !is_link("https://www.mindat.org"));
}

#[test]
fn a_link_that_is_wrong_in_any_way_is_refused() {
    for bad in [
        "https://www.mindat.org/limoniter_handoff.php",
        "limoniter://mindat-other?host=www.mindat.org&token=0123456789abcdef0123456789abcdef0123456789abcdef",
        "limoniter://mindat-edit?token=0123456789abcdef0123456789abcdef0123456789abcdef",
        "limoniter://mindat-edit?host=www.mindat.org",
        "limoniter://mindat-edit?host=www.mindat.org&token=0123456789ABCDEF0123456789abcdef0123456789abcdef",
        "limoniter://mindat-edit?host=www.mindat.org&token=0123456789abcdef",
        "limoniter://mindat-edit?host=www.mindat.org&token=0123456789abcdef0123456789abcdef0123456789abcdeg",
        "limoniter://mindat-edit?host=www.mindat.org&token=0123456789abcdef0123456789abcdef0123456789abcdef00",
        "limoniter://mindat-edit?host=www.mindat.org&host=evil.example&token=0123456789abcdef0123456789abcdef0123456789abcdef",
    ] {
        assert!(parse_link(bad).is_err(), "{bad}");
    }
}

#[test]
fn the_link_s_host_must_be_on_the_list() {
    for host in ["www.mindat.org.evil", "user@www.mindat.org", "www.mindat.org:8443", "127.0.0.1:8124", "evil.example"] {
        let link = parse_link(&format!("limoniter://mindat-edit?host={}&token={TOKEN}", crate::mindat_web::encode(host))).unwrap();
        assert!(crate::mindat_web::allowed(&link.host, true).is_err(), "{host}");
    }
    let dev = parse_link(&format!("limoniter://mindat-edit?host=127.0.0.1%3A8123&token={TOKEN}")).unwrap();
    assert!(crate::mindat_web::allowed(&dev.host, false).is_err(), "only with the setting on");
    assert_eq!(crate::mindat_web::allowed(&dev.host, true).unwrap().base, "http://127.0.0.1:8123");
}

#[test]
fn the_boundary_is_fetched_with_the_token_and_opened_as_a_map() {
    let (address, seen) = serve(|_| reply("200 OK", "application/geo+json; charset=utf-8", GOT));
    let server = server_at(&address);
    let answer = HttpWeb.get(&get_url(&server, TOKEN), None).unwrap();
    let handoff = parse_get(&answer).unwrap();
    assert!(seen.lock().unwrap()[0].starts_with(&format!("GET /limoniter_handoff.php?action=get&token={TOKEN} ")));
    assert_eq!((handoff.locality_id, handoff.name.as_str(), handoff.parent_id), (Some(43981), "Tsumeb", Some(43980)));
    assert_eq!(handoff.expires, "2026-12-09T03:11:53+00:00");
    assert!(handoff.has_boundary);
    let geo = crate::geojson::parse(&handoff.text);
    assert_eq!(geo.features.len(), 1);
    assert!(crate::json_edit::is_geojson(&handoff.text));
    // No boundary yet: an empty map to draw on, still with the locality's properties.
    let empty = parse_get(&Answer { status: 200, body: GOT.replace(r#""geometry":{"type":"Polygon","coordinates":[[[17.6,-19.3],[17.8,-19.3],[17.8,-19.1],[17.6,-19.1],[17.6,-19.3]]]}"#, r#""geometry":null"#).into_bytes(), url: String::new() }).unwrap();
    assert!(!empty.has_boundary);
    assert!(empty.text.contains("\"geometry\": null"));
    assert!(crate::geojson::parse(&empty.text).bbox.is_none());
    // A new locality with no number or name yet.
    let new = parse_get(&Answer { status: 200, body: br#"{"type":"Feature","properties":{"handoff":true,"locality_id":null,"name":"","path":"","parent_id":null,"expires":"x"},"geometry":null}"#.to_vec(), url: String::new() }).unwrap();
    assert_eq!((new.locality_id, new.parent_id, new.name.as_str()), (None, None, "New locality"));
    // Something that isn't a handoff isn't taken as one.
    assert!(parse_get(&Answer { status: 200, body: br#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{},"geometry":null}]}"#.to_vec(), url: String::new() }).is_err());
}

#[test]
fn each_refusal_of_a_fetch_is_said_in_mindats_words() {
    for (status, body) in [
        ("404 Not Found", r#"{"error":"bad_token","message":"This Limoniter link is not valid. Start again from the mindat edit page."}"#),
        ("410 Gone", r#"{"error":"expired","message":"This Limoniter link has expired. Start again from the mindat edit page."}"#),
        ("405 Method Not Allowed", r#"{"error":"bad_method","message":"Use GET."}"#),
    ] {
        let (address, _) = serve(move |_| reply(status, "application/json", body));
        let answer = HttpWeb.get(&get_url(&server_at(&address), TOKEN), None).unwrap();
        let said = parse_get(&answer).unwrap_err();
        let wanted: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(said, wanted["message"].as_str().unwrap(), "{status}");
    }
}

#[test]
fn the_parent_outline_is_a_reference_and_404_means_none() {
    let (address, seen) = serve(|asked| {
        if asked.starts_with("GET /gjson-43980.html?format=feature ") {
            reply("200 OK", "application/geo+json", r#"{"type":"FeatureCollection","features":[{"type":"Feature","id":43980,"properties":{"name":"Oshikoto Region","attribution":"mindat.org"},"geometry":{"type":"Polygon","coordinates":[[[16,-20],[19,-20],[19,-18],[16,-18],[16,-20]]]}}]}"#)
        } else {
            reply("404 Not Found", "application/json", r#"{"error":"no_polygon","id":1,"message":"none"}"#)
        }
    });
    let server = server_at(&address);
    let parent = parse_parent(&HttpWeb.get(&parent_url(&server, 43980), None).unwrap(), 43980).unwrap().unwrap();
    assert_eq!(parent.len(), 1);
    assert_eq!(parse_parent(&HttpWeb.get(&parent_url(&server, 1), None).unwrap(), 1).unwrap(), None);
    assert!(seen.lock().unwrap()[0].starts_with("GET /gjson-43980.html?format=feature "));
}

fn map(features: &str) -> Geo {
    crate::geojson::parse(&format!(r#"{{"type":"FeatureCollection","features":[{features}]}}"#))
}

const A: &str = r#"{"type":"Feature","properties":{},"geometry":{"type":"Polygon","coordinates":[[[0,0],[2,0],[2,2],[0,2],[0,0]]]}}"#;
const B: &str = r#"{"type":"Feature","properties":{},"geometry":{"type":"Polygon","coordinates":[[[1,1],[3,1],[3,3],[1,3],[1,1]]]}}"#;
const FAR: &str = r#"{"type":"Feature","properties":{},"geometry":{"type":"Polygon","coordinates":[[[10,10],[11,10],[11,11],[10,11],[10,10]]]}}"#;
const EMPTY: &str = r#"{"type":"Feature","properties":{"handoff":true},"geometry":null}"#;

#[test]
fn polygons_are_unioned_into_one_boundary_and_lines_and_points_refused() {
    // One polygon goes as it is.
    assert!(matches!(boundary(&map(A)).unwrap(), Geom::Polygon(_)));
    // Two that overlap become one.
    let Geom::Polygon(rings) = boundary(&map(&format!("{A},{B}"))).unwrap() else { panic!("one polygon") };
    let area = crate::geo_calc::polygon_area_m2(&rings);
    let square = crate::geo_calc::polygon_area_m2(&[vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.0, 0.0]]]);
    assert!((area / square - 7.0).abs() < 0.05, "two 2x2 squares overlapping by one: {}", area / square);
    // One far away stays a part of its own; the null geometry the handoff started with is no part at all.
    let Geom::MultiPolygon(parts) = boundary(&map(&format!("{EMPTY},{A},{B},{FAR}"))).unwrap() else { panic!("a multipolygon") };
    assert_eq!(parts.len(), 2);
    // A MultiPolygon drawn as one feature counts as its polygons.
    assert!(matches!(boundary(&map(r#"{"type":"Feature","properties":{},"geometry":{"type":"MultiPolygon","coordinates":[[[[0,0],[1,0],[1,1],[0,0]]],[[[5,5],[6,5],[6,6],[5,5]]]]}}"#)).unwrap(), Geom::MultiPolygon(_)));
    // Lines and points are refused in words.
    let line = boundary(&map(&format!(r#"{A},{{"type":"Feature","properties":{{}},"geometry":{{"type":"LineString","coordinates":[[0,0],[1,1]]}}}}"#))).unwrap_err();
    assert!(line.contains("a line"), "{line}");
    let points = boundary(&map(&format!(r#"{A},{{"type":"Feature","properties":{{}},"geometry":{{"type":"MultiPoint","coordinates":[[0,0],[1,1]]}}}}"#))).unwrap_err();
    assert!(points.contains("2 points"), "{points}");
    assert!(boundary(&map(EMPTY)).unwrap_err().contains("draw a polygon"));
}

fn handoff() -> Handoff {
    parse_get(&Answer { status: 200, body: GOT.as_bytes().to_vec(), url: String::new() }).unwrap()
}

#[test]
fn the_boundary_is_sent_unioned_as_one_feature_and_warnings_come_back() {
    let (address, seen) = serve(|_| reply("200 OK", "application/json", r#"{"ok":true,"version":2,"warnings":["Polygon 1: edges cross near 17.70000, -19.20000 (lon, lat)."]}"#));
    let server = server_at(&address);
    let text = format!(r#"{{"type":"FeatureCollection","features":[{A},{B}]}}"#);
    let sent = send(&HttpWeb, &server, TOKEN, &handoff(), &text).unwrap();
    assert_eq!(sent, Sent::Taken { version: 2, warnings: vec!["Polygon 1: edges cross near 17.70000, -19.20000 (lon, lat).".into()] });
    let asked = seen.lock().unwrap()[0].clone();
    assert!(asked.starts_with(&format!("POST /limoniter_handoff.php?action=put&token={TOKEN} HTTP/1.1")), "{asked}");
    assert!(asked.to_ascii_lowercase().contains("content-type: application/geo+json"));
    let body: serde_json::Value = serde_json::from_str(&asked[asked.find("\r\n\r\n").unwrap() + 4..]).unwrap();
    assert_eq!(body["type"], "FeatureCollection");
    let features = body["features"].as_array().unwrap();
    assert_eq!(features.len(), 1, "exactly one feature");
    assert_eq!(features[0]["geometry"]["type"], "Polygon", "the two were unioned before sending");
    assert_eq!(features[0]["properties"]["locality_id"], 43981);
    // Lines are refused before anything is sent.
    let before = seen.lock().unwrap().len();
    let lined = format!(r#"{{"type":"FeatureCollection","features":[{A},{{"type":"Feature","properties":{{}},"geometry":{{"type":"LineString","coordinates":[[0,0],[1,1]]}}}}]}}"#);
    assert!(send(&HttpWeb, &server, TOKEN, &handoff(), &lined).is_err());
    assert_eq!(seen.lock().unwrap().len(), before, "nothing was sent");
}

#[test]
fn each_refusal_of_a_send_is_shown_and_an_expired_link_known() {
    let cases = [
        ("404 Not Found", r#"{"error":"bad_token","message":"This Limoniter link is not valid. Start again from the mindat edit page."}"#, false),
        ("410 Gone", r#"{"error":"expired","message":"This Limoniter link has expired. Start again from the mindat edit page."}"#, true),
        ("405 Method Not Allowed", r#"{"error":"bad_method","message":"Use POST."}"#, false),
        ("413 Payload Too Large", r#"{"error":"too_large","message":"The boundary is larger than 10 MB."}"#, false),
        ("422 Unprocessable Content", r#"{"error":"bad_geometry","message":"Polygon 1, ring 1 has fewer than 4 positions."}"#, false),
    ];
    for (status, body, gone) in cases {
        let (address, _) = serve(move |_| reply(status, "application/json", body));
        let sent = send(&HttpWeb, &server_at(&address), TOKEN, &handoff(), &format!(r#"{{"type":"FeatureCollection","features":[{A}]}}"#)).unwrap();
        let wanted: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(sent, Sent::Refused { message: wanted["message"].as_str().unwrap().to_string(), expired: gone }, "{status}");
    }
    // Without mindat's own words, ours.
    let bare = |status: u16| parse_put(&Answer { status, body: Vec::new(), url: String::new() });
    assert!(matches!(bare(410), Sent::Refused { expired: true, ref message } if message.contains("expired")));
    assert!(matches!(bare(413), Sent::Refused { expired: false, ref message } if message.contains("10 MB")));
    assert!(matches!(bare(500), Sent::Refused { expired: false, ref message } if message.contains("500")));
}

#[test]
fn the_time_left_is_told_in_words() {
    let at = seconds_of("2026-12-09T03:11:53+00:00").unwrap();
    assert_eq!(seconds_of("2026-12-09T04:11:53+01:00"), Some(at), "the same moment in another zone");
    assert_eq!(time_left(at, at - 2 * 3600).as_deref(), Some("2 h 0 min"));
    assert_eq!(time_left(at, at - 90).as_deref(), Some("2 min"));
    assert_eq!(time_left(at, at), None);
    assert!(local_time("2026-12-09T03:11:53+00:00").is_some_and(|t| t.len() == 5));
    assert_eq!(seconds_of("soon"), None);
}

/// By hand only: a whole round trip with a real token from mindat's test server (made on its edit page), never in a
/// normal run: LIMONITER_MINDAT_TOKEN=... cargo test --release --offline mindat_edit::tests::by_hand -- --ignored --nocapture
#[test]
#[ignore = "talks to mindat's test server on 127.0.0.1:8123 with a real token"]
fn by_hand_round_trip_on_the_test_server() {
    let token = std::env::var("LIMONITER_MINDAT_TOKEN").expect("a token");
    let link = parse_link(&format!("limoniter://mindat-edit?host=127.0.0.1%3A8123&token={token}")).unwrap();
    let server = crate::mindat_web::allowed(&link.host, true).unwrap();
    let got = parse_get(&HttpWeb.get(&get_url(&server, &link.token), None).unwrap()).unwrap();
    println!("got {:?} {:?} parent {:?} version {} expires {} boundary {}", got.locality_id, got.name, got.parent_id, got.version, got.expires, got.has_boundary);
    if let Some(parent) = got.parent_id {
        let outline = parse_parent(&HttpWeb.get(&parent_url(&server, parent), None).unwrap(), parent).unwrap();
        println!("parent {parent}: {:?} features", outline.map(|f| f.len()));
    }
    // Sent back as it came, with a small square added beside it, so the union and the version can be seen.
    let geo = crate::geojson::parse(&got.text);
    let b = geo.bbox.unwrap_or([17.6, -19.3, 17.8, -19.1]);
    let square = format!(r#"{{"type":"Feature","properties":{{}},"geometry":{{"type":"Polygon","coordinates":[[[{w},{s}],[{e},{s}],[{e},{n}],[{w},{n}],[{w},{s}]]]}}}}"#, w = b[2] - 0.01, e = b[2] + 0.02, s = b[1], n = b[1] + 0.03);
    let features: Vec<String> = got.text.lines().map(str::to_string).collect();
    let text = features.join("\n").replacen("\"features\": [", &format!("\"features\": [{square},"), 1);
    let sent = send(&HttpWeb, &server, &link.token, &got, &text).unwrap();
    println!("sent: {sent:?}");
    let again = parse_get(&HttpWeb.get(&get_url(&server, &link.token), None).unwrap()).unwrap();
    println!("got again: version {} boundary {}", again.version, again.text.len());
}
