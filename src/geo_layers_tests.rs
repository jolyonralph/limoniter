use super::*;

const T: TileId = TileId { z: 5, x: 17, y: 11 };

/// A made-up value, only for these tests.
fn keys_with(name: &str, value: &str) -> Keys {
    let mut k = Keys::default();
    k.set(name, value);
    k
}

#[test]
fn every_layer_has_what_it_needs_and_a_template_that_makes_a_url() {
    let mut ids = std::collections::HashSet::new();
    let mut all = Keys::default();
    for need in needs() {
        all.set(need.name, "test-value");
    }
    for l in LAYERS {
        assert!(ids.insert(l.id), "{} twice", l.id);
        assert!(l.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'), "{}", l.id);
        assert!(!l.name.is_empty() && !l.credit.is_empty() && !l.licence.is_empty(), "{}", l.id);
        assert!(l.credit_link.starts_with("https://"), "{}", l.id);
        assert!(l.min_zoom <= l.max_zoom && l.max_zoom <= 19, "{}", l.id);
        let url = l.tile_url(T, &all).unwrap_or_else(|| panic!("{} gives no address", l.id));
        assert!(url.starts_with("https://") && !url.contains('{') && !url.contains(' '), "{url}");
        for part in ["{z}", "{x}", "{y}"] {
            // Quadkey layers could leave these out; none do yet.
            assert!(l.url.contains(part) || l.url.contains("{q}"), "{} lacks {part}", l.id);
        }
        if !l.subdomains.is_empty() {
            assert!(l.url.contains("{s}"), "{}", l.id);
        }
        if let Some(need) = l.need {
            // Without anything typed, only a layer with a default (mindat's tile version) has an address.
            assert!(l.url.contains("{key}") && l.tile_url(T, &Keys::default()).is_some() == need.default.is_some(), "{}", l.id);
        }
        if let Some(b) = l.bounds {
            assert!(b[0] < b[2] && b[1] < b[3] && b[0] >= -180.0 && b[2] <= 180.0 && b[1] >= -90.0 && b[3] <= 90.0, "{}", l.id);
        }
    }
    assert!(LAYERS.iter().any(|l| l.kind == Kind::Base) && LAYERS.iter().any(|l| l.kind == Kind::Overlay));
    // Bases come first, so the chooser can list them as they are.
    let first_overlay = LAYERS.iter().position(|l| l.kind == Kind::Overlay).unwrap();
    assert!(LAYERS[first_overlay..].iter().all(|l| l.kind == Kind::Overlay));
}

#[test]
fn the_layers_asked_for_are_in_the_table_with_their_addresses() {
    let none = Keys::default();
    assert_eq!(find("osm").unwrap().tile_url(T, &none).unwrap(), "https://tile.openstreetmap.org/5/17/11.png");
    assert_eq!(find("macrostrat").unwrap().tile_url(T, &none).unwrap(), "https://tiles.macrostrat.org/carto/5/17/11.png");
    let macrostrat = find("macrostrat").unwrap();
    assert_eq!((macrostrat.credit, macrostrat.licence, macrostrat.kind), ("Macrostrat", "CC-BY 4.0", Kind::Overlay));
    // Esri, USGS and basemap.at put y before x.
    assert_eq!(find("esri-topo").unwrap().tile_url(T, &none).unwrap(), "https://server.arcgisonline.com/ArcGIS/rest/services/World_Topo_Map/MapServer/tile/5/11/17");
    assert!(find("basemap-at").unwrap().tile_url(T, &none).unwrap().ends_with("/google3857/5/11/17.png"));
    assert!(find("geoportail").unwrap().tile_url(T, &none).unwrap().ends_with("&TILEMATRIX=5&TILEROW=11&TILECOL=17"));
    // Left out, as the table says.
    for left_out in ["google", "esri-delorme", "hikebike", "nls-historic"] {
        assert!(find(left_out).is_none());
    }
    // The whole of the mindat table (six bases with OpenStreetMap, eleven overlays with Macrostrat).
    let earth = |k: Kind| LAYERS.iter().filter(|l| l.kind == k && l.proj == crate::geo_proj::Projection::Mercator).count();
    assert_eq!(earth(Kind::Base), 6);
    assert_eq!(earth(Kind::Overlay), 11);
}

#[test]
fn subdomains_are_spread_by_tile_and_the_same_tile_always_gets_the_same_one() {
    let topo = find("opentopomap").unwrap();
    let none = Keys::default();
    let hosts: std::collections::HashSet<String> = (0..6).map(|x| topo.tile_url(TileId { z: 4, x, y: 3 }, &none).unwrap()[8..9].to_string()).collect();
    assert_eq!(hosts, ["a", "b", "c"].iter().map(|s| s.to_string()).collect());
    assert_eq!(topo.tile_url(T, &none), topo.tile_url(T, &none));
}

#[test]
fn a_layer_that_needs_a_key_waits_for_it_and_the_key_is_made_safe_in_the_address() {
    let density = find("mindat-density").unwrap();
    let need = density.need.unwrap();
    // mindat's own version is used until another is typed.
    assert_eq!(density.ready(&Keys::default()), Ready::Yes);
    assert_eq!(density.tile_url(T, &Keys::default()).unwrap(), "https://www.mindat.org/tiles/locality-density/v2/5/17/11.png");
    let keys = keys_with(need.name, "v 2/3");
    assert_eq!(density.ready(&keys), Ready::Yes);
    assert_eq!(density.tile_url(T, &keys).unwrap(), "https://www.mindat.org/tiles/locality-density/v%202%2F3/5/17/11.png");
    // An empty value is no value.
    assert_eq!(keys_with(need.name, "  ").get(need.name), None);
    assert_eq!(needs(), vec![need]);
    // A made-up layer with a key in the query.
    let made_up = Layer { need: Some(Need { name: "k", label: "a key", setting: "Test key", secret: true, default: None }), ..layer("t", "T", Kind::Overlay, "https://tiles.example.test/{z}/{x}/{y}.png?key={key}", (0, 5), "c", "https://c.example.test/", "l") };
    assert_eq!(made_up.tile_url(T, &keys_with("k", "abc123")).unwrap(), "https://tiles.example.test/5/17/11.png?key=abc123");
    assert!(made_up.tile_url(T, &Keys::default()).is_none());
}

#[test]
fn keys_round_trip_and_ignore_rubbish() {
    let mut keys = Keys::default();
    keys.set("a", "1");
    keys.set("b", "two words");
    assert_eq!(Keys::parse(&keys.text()), keys);
    assert_eq!(Keys::parse("junk\n=x\nc=\n d = 4 \n").get("d"), Some("4"));
    keys.set("a", "");
    assert_eq!(keys.get("a"), None);
}

#[test]
fn quadkeys_are_the_bing_ones() {
    assert_eq!(quadkey(TileId { z: 3, x: 3, y: 5 }), "213");
    assert_eq!(quadkey(TileId { z: 0, x: 0, y: 0 }), "");
    let q = Layer { url: "https://q.example.test/{q}.png", ..*find("osm").unwrap() };
    assert_eq!(q.tile_url(TileId { z: 3, x: 3, y: 5 }, &Keys::default()).unwrap(), "https://q.example.test/213.png");
}

#[test]
fn nothing_shows_below_a_layers_first_zoom_and_it_stretches_past_its_last() {
    let l = find("esri-historic").unwrap();
    assert!(!l.shows_at(7.9) && l.shows_at(8.0) && l.shows_at(21.0));
    // Past its deepest zoom the tiles asked for stay at that zoom.
    let tiles = crate::geo_tiles::visible_tiles(20.0, [0.25, 0.4], 600.0, 400.0, l.max_zoom, l.bounds);
    assert!(!tiles.is_empty() && tiles.iter().all(|t| t.z == 15));
    // Where it has no tiles, none are asked for (Esri's is the USA's: this is Europe).
    let europe = crate::geo_tiles::visible_tiles(10.0, [0.53, 0.30], 600.0, 400.0, l.max_zoom, l.bounds);
    assert!(europe.is_empty());
    let us = crate::geo_tiles::visible_tiles(10.0, [0.28, 0.33], 600.0, 400.0, l.max_zoom, l.bounds);
    assert!(!us.is_empty());
}

#[test]
fn a_selection_round_trips_and_only_shows_layers_in_the_table() {
    let mut s = Selection::default();
    assert_eq!(s.visible().len(), 1);
    s.set_overlay("macrostrat", true);
    s.set_overlay("macrostrat", true);
    s.set_overlay("esri-hillshade", true);
    s.overlays[1].1 = 0.4;
    assert_eq!(s.overlays.len(), 2);
    assert_eq!(Selection::parse(&s.text()), s);
    // Overlay below, base first.
    let ids: Vec<&str> = s.visible().iter().map(|(l, _)| l.id).collect();
    assert_eq!(ids, vec!["osm", "macrostrat", "esri-hillshade"]);
    s.base = None;
    assert_eq!(Selection::parse(&s.text()).base, None);
    // An overlay can't be a base and vice versa; unknown ids vanish; opacity is held to 0..1.
    let odd = Selection::parse("base=macrostrat;over=osm:1,nope:1,esri-topo:5");
    assert!(odd.visible().is_empty());
    assert_eq!(Selection::parse("over=macrostrat:7").overlays[0].1, 1.0);
    s.set_overlay("macrostrat", false);
    assert!(!s.has_overlay("macrostrat"));
}

#[test]
fn choices_are_remembered_per_file_with_a_default() {
    let mut p = LayerPrefs::default();
    let mut geology = Selection::default();
    geology.set_overlay("macrostrat", true);
    p.remember("/maps/a.geojson", &geology);
    assert_eq!(p.for_file("/maps/a.geojson"), geology);
    assert_eq!(p.for_file("/maps/other.geojson"), Selection::default());
    // A new default reaches files with no choice of their own.
    p.default = geology.clone();
    assert_eq!(p.for_file("/maps/other.geojson"), geology);
    let again = LayerPrefs::parse(&p.text());
    assert_eq!(again, p);
    // Choosing the default again forgets the file's own choice.
    p.remember("/maps/a.geojson", &geology);
    assert!(p.files.is_empty());
    for n in 0..300 {
        p.remember(&format!("/f{n}"), &Selection::default());
    }
    assert_eq!(p.files.len(), MOST_FILES);
    assert_eq!(p.files.last().unwrap().0, "/f299");
}

// ---------- The Moon and the polar maps ----------

#[test]
fn each_map_has_its_own_layers_and_a_selection_remembers_the_map() {
    use crate::geo_proj::Projection;
    let moon = find("moon-opm").unwrap();
    assert_eq!((moon.proj, moon.kind), (Projection::Moon, Kind::Base));
    assert_eq!(find("esri-arctic-imagery").unwrap().proj, Projection::ArcticEsri);
    assert_eq!(find("esri-antarctic-imagery").unwrap().proj, Projection::Antarctic);
    assert_eq!(find("osm").unwrap().proj, Projection::Mercator);
    // Changing the map changes the base to the first made for it, and takes overlays that aren't for it.
    let mut s = Selection::default();
    s.set_overlay("macrostrat", true);
    s.set_map(Projection::Moon);
    assert_eq!(s.base.as_deref(), Some("moon-opm"));
    assert!(s.overlays.is_empty());
    assert_eq!(s.visible().iter().map(|(l, _)| l.id).collect::<Vec<_>>(), ["moon-opm"]);
    s.set_map(Projection::Arctic);
    assert_eq!(s.base, None, "no tiles are made for EPSG:3995: the coastlines show");
    assert!(s.visible().is_empty());
    s.set_map(Projection::ArcticEsri);
    s.set_overlay("esri-arctic-names", true);
    assert_eq!(s.visible().iter().map(|(l, _)| l.id).collect::<Vec<_>>(), ["esri-arctic-ocean", "esri-arctic-names"]);
    // It is written and read back, and the old files with no map are the Earth's.
    assert!(s.text().contains("map=arctic-esri"));
    assert_eq!(Selection::parse(&s.text()), s);
    assert_eq!(Selection::parse("base=osm;over=").map, Projection::Mercator);
    assert!(!Selection::default().text().contains("map="), "an Earth selection is written as it always was");
    // A layer left over from another map isn't drawn.
    let stale = Selection { base: Some("osm".into()), overlays: vec![], map: Projection::Moon };
    assert!(stale.visible().is_empty());
}

use crate::geo_tiles::Fetch;
use std::sync::Arc;

struct Moonlight {
    asked: Mutex<Vec<String>>,
}

impl Fetch for Moonlight {
    fn get(&self, url: &str, user_agent: &str, _: Option<&str>) -> Result<crate::geo_tiles::Reply, String> {
        assert_eq!(user_agent, crate::geo_tiles::USER_AGENT);
        self.asked.lock().unwrap().push(url.to_string());
        Ok(crate::geo_tiles::Reply::Tile { bytes: vec![1, 2, 3], cache_control: None, etag: None })
    }
}

#[test]
fn moon_and_polar_tiles_are_asked_for_from_a_fake_server_at_their_own_addresses() {
    use crate::geo_tiles::{Loader, TileKey, visible_placed_in};
    let fake = Arc::new(Moonlight { asked: Mutex::new(Vec::new()) });
    let dir = std::env::temp_dir().join(format!("limoniter-moon-tiles-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let loader = Loader::new(fake.clone(), &dir);
    let keys = Keys::default();
    // The Moon, whole, at zoom 2: tiles like the Earth's, with the Moon's address.
    let moon = find("moon-opm").unwrap();
    let placed = visible_placed_in(2.0, [0.5, 0.5], 1024.0, 1024.0, moon.max_zoom, moon.bounds, true);
    let distinct: std::collections::HashSet<_> = placed.iter().map(|(id, _)| *id).collect();
    assert_eq!(distinct.len(), 16, "every tile of zoom 2 is on screen (some are seen again past the world's edge)");
    // Only two are asked for at once, as the policy has it; the map asks again as they arrive. Ask for the one wanted.
    let wanted = crate::geo_tiles::TileId { z: 2, x: 1, y: 3 };
    assert!(placed.iter().any(|(id, _)| *id == wanted));
    loader.request(TileKey { layer: moon.id, id: wanted }, moon.tile_url(wanted, &keys).unwrap());
    for _ in 0..500 {
        if !loader.busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
    let asked = fake.asked.lock().unwrap().clone();
    assert!(asked.contains(&"https://cartocdn-gusc.global.ssl.fastly.net/opmbuilder/api/v1/map/named/opm-moon-basemap-v0-1/all/2/1/3.png".to_string()), "{asked:?}");
    // Esri's polar tiles are numbered level, row, column. A polar map never repeats sideways: the world has an edge.
    let arctic = find("esri-arctic-imagery").unwrap();
    assert_eq!(arctic.tile_url(crate::geo_tiles::TileId { z: 3, x: 5, y: 2 }, &keys).unwrap(), "https://server.arcgisonline.com/arcgis/rest/services/Polar/Arctic_Imagery/MapServer/tile/3/2/5");
    let wide = visible_placed_in(1.0, [0.5, 0.5], 4000.0, 400.0, arctic.max_zoom, None, false);
    assert!(wide.iter().all(|(id, column)| id.x < 2 && *column >= 0 && *column < 2), "{wide:?}");
    let repeating = visible_placed_in(1.0, [0.5, 0.5], 4000.0, 400.0, arctic.max_zoom, None, true);
    assert!(repeating.len() > wide.len());
    let _ = std::fs::remove_dir_all(dir);
}
