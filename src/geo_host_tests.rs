use super::super::tests::{app_with, draw};
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

const MAP: [&str; 3] = [r#"{"type":"FeatureCollection","features":["#, r#"{"type":"Feature","properties":{"name":"A"},"geometry":{"type":"Point","coordinates":[10,50]}}"#, "]}"];

fn open(app: &mut Limoniter, name: &str, lines: &[&str]) {
    let doc = app.doc();
    doc.text.set_content(lines.iter().map(|l| (*l).to_string()).collect());
    doc.path = Some(PathBuf::from(name));
}

#[test]
fn geojson_is_found_by_name_and_by_what_json_says() {
    let (mut app, _ctx) = app_with("");
    open(&mut app, "places.geojson", &MAP);
    assert_eq!(Limoniter::preview_kind(&app.docs[app.active]), Some(preview::Kind::GeoJson));
    open(&mut app, "places.json", &MAP);
    assert_eq!(Limoniter::preview_kind(&app.docs[app.active]), Some(preview::Kind::GeoJson), "a .json whose type is FeatureCollection");
    open(&mut app, "data.json", &[r#"{"type":"person","name":"x"}"#]);
    assert_ne!(Limoniter::preview_kind(&app.docs[app.active]), Some(preview::Kind::GeoJson));
    open(&mut app, "notes.txt", &MAP);
    assert_ne!(Limoniter::preview_kind(&app.docs[app.active]), Some(preview::Kind::GeoJson), "only JSON files are looked into");
}

#[test]
fn the_map_draws_and_follows_the_text() {
    let (mut app, ctx) = app_with("");
    open(&mut app, "places.geojson", &MAP);
    app.doc().preview_view = settings::PreviewView::Full;
    draw(&mut app, &ctx, Vec::new());
    let id = app.docs[app.active].id;
    let tab = app.geo.tabs.get(&id).expect("the map was read");
    let State::Ready(geo, _) = &tab.state else { panic!("small files are read at once") };
    assert_eq!(geo.features.len(), 1);
    assert!(tab.view.started, "fitted to the data on the first draw");
    // Editing re-reads it, keeping the view.
    let centre = tab.view.centre;
    app.doc().text.set_content(MAP.iter().map(|l| (*l).to_string()).chain(["".to_string()]).collect());
    draw(&mut app, &ctx, Vec::new());
    let tab = app.geo.tabs.get(&id).unwrap();
    assert_eq!(tab.view.centre, centre);
    assert_eq!(tab.version, app.docs[app.active].text.version());
}

#[test]
fn nothing_is_fetched_while_the_setting_is_off() {
    let (app, _ctx) = app_with("");
    assert!(!app.prefs.geo_osm, "off by default");
    let mut host = GeoHost::default();
    let made = AtomicUsize::new(0);
    for _ in 0..3 {
        assert!(
            host.tiles_for(false, || {
                made.fetch_add(1, Ordering::SeqCst);
                None
            })
            .is_none()
        );
    }
    assert_eq!(made.load(Ordering::SeqCst), 0, "no loader is even made");
    // On, it's made once, and turning it off drops it.
    let dir = std::env::temp_dir().join(format!("limoniter-geo-host-{}", std::process::id()));
    struct Never;
    impl Fetch for Never {
        fn get(&self, _: &str, _: &str, _: Option<&str>) -> Result<crate::geo_tiles::Reply, String> {
            Err("tests never touch the network".into())
        }
    }
    assert!(host.tiles_for(true, || Some(Loader::new(Arc::new(Never), &dir))).is_some());
    assert!(host.tiles_for(true, || panic!("made twice")).is_some());
    assert!(host.tiles_for(false, || None).is_none() && host.tiles.is_none());
}

#[test]
fn the_default_drawing_never_makes_tiles() {
    let (mut app, ctx) = app_with("");
    open(&mut app, "places.geojson", &MAP);
    app.doc().preview_view = settings::PreviewView::Full;
    draw(&mut app, &ctx, Vec::new());
    assert!(app.geo.tiles.is_none());
}

#[test]
fn big_files_are_read_in_the_background() {
    let (mut app, ctx) = app_with("");
    let mut lines = vec![r#"{"type":"MultiPoint","coordinates":["#.to_string()];
    for i in 0..30_000 {
        lines.push(format!("[{},{}],", f64::from(i % 360) - 180.0, f64::from(i % 160) - 80.0));
    }
    lines.push("[0,0]]}".to_string());
    app.doc().text.set_content(lines);
    app.doc().path = Some(PathBuf::from("big.geojson"));
    app.doc().preview_view = settings::PreviewView::Full;
    draw(&mut app, &ctx, Vec::new());
    let began = std::time::Instant::now();
    loop {
        draw(&mut app, &ctx, Vec::new());
        let id = app.docs[app.active].id;
        if matches!(app.geo.tabs[&id].state, State::Ready(..)) {
            break;
        }
        assert!(began.elapsed() < std::time::Duration::from_secs(20), "never finished reading");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let id = app.docs[app.active].id;
    let State::Ready(geo, _) = &app.geo.tabs[&id].state else { unreachable!() };
    assert_eq!(geo.points, 30_001);
}

// ---------- Editing on the map ----------

const SQUARE: [&str; 3] = [r#"{"type":"FeatureCollection","features":["#, r#"{"type":"Feature","properties":{"name":"sq"},"geometry":{"type":"Polygon","coordinates":[[[0,0],[10,0],[10,10],[0,10],[0,0]]]}}"#, "]}"];

fn text_of(app: &Limoniter) -> String {
    app.docs[app.active].text.all_lines().join("\n")
}

fn frame_of(app: &Limoniter) -> crate::geo_view::Frame {
    let id = app.docs[app.active].id;
    app.geo.tabs[&id].frame.expect("the map was drawn")
}

fn ready(app: &mut Limoniter, ctx: &egui::Context) {
    app.doc().preview_view = settings::PreviewView::Full;
    draw(app, ctx, Vec::new());
    draw(app, ctx, Vec::new());
}

fn click(app: &mut Limoniter, ctx: &egui::Context, at: egui::Pos2) {
    use egui::{Event, PointerButton};
    let m = egui::Modifiers::NONE;
    draw(app, ctx, vec![Event::PointerMoved(at)]);
    draw(app, ctx, vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: m }]);
    draw(app, ctx, vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: m }]);
    draw(app, ctx, Vec::new());
    draw(app, ctx, Vec::new());
}

fn drag(app: &mut Limoniter, ctx: &egui::Context, from: egui::Pos2, to: egui::Pos2) {
    use egui::{Event, PointerButton};
    let m = egui::Modifiers::NONE;
    draw(app, ctx, vec![Event::PointerMoved(from)]);
    draw(app, ctx, vec![Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: m }]);
    for k in 1..=4 {
        let p = from + (to - from) * (k as f32 / 4.0);
        draw(app, ctx, vec![Event::PointerMoved(p)]);
    }
    draw(app, ctx, vec![Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: m }]);
    draw(app, ctx, Vec::new());
    draw(app, ctx, Vec::new());
}

fn tab_of(app: &mut Limoniter) -> &mut GeoTab {
    let id = app.docs[app.active].id;
    app.geo.tabs.get_mut(&id).unwrap()
}

#[test]
fn a_click_with_the_point_tool_adds_a_feature_and_undo_takes_it_away() {
    let (mut app, ctx) = app_with("");
    open(&mut app, "places.geojson", &MAP);
    ready(&mut app, &ctx);
    tab_of(&mut app).draw.tool = Tool::Point;
    let before = text_of(&app);
    let frame = frame_of(&app);
    let at = frame.rect.center() + egui::vec2(80.0, 60.0);
    let want = frame.screen_to_lon_lat(at);
    click(&mut app, &ctx, at);
    let after = text_of(&app);
    let geo = geojson::parse(&after);
    assert_eq!(geo.features.len(), 2, "{after}");
    let Some(crate::geojson::Shape::Point(p)) = geo.features[1].shapes.first() else { panic!("{after}") };
    assert!((p[0] - want[0]).abs() < 0.0001 && (p[1] - want[1]).abs() < 0.0001, "{p:?} {want:?}");
    assert_eq!(tab_of(&mut app).draw.selection.iter().copied().collect::<Vec<_>>(), [1], "the new feature is selected");
    app.doc().text.undo();
    assert_eq!(text_of(&app), before, "one undo step");
}

#[test]
fn dragging_a_vertex_changes_only_that_vertex() {
    let (mut app, ctx) = app_with("");
    open(&mut app, "sq.geojson", &SQUARE);
    ready(&mut app, &ctx);
    tab_of(&mut app).draw.select_only(0);
    draw(&mut app, &ctx, Vec::new());
    let frame = frame_of(&app);
    let from = frame.lon_lat_to_screen(10.0, 10.0);
    drag(&mut app, &ctx, from, from + egui::vec2(-40.0, 30.0));
    let after = text_of(&app);
    let geo = geojson::parse(&after);
    let Some(crate::geojson::Shape::Polygon(r)) = geo.features[0].shapes.first() else { panic!() };
    assert!(r[0][2][0] < 10.0 && r[0][2][1] < 10.0, "moved: {:?}", r[0][2]);
    assert_eq!(r[0][0], [0.0, 0.0]);
    assert_eq!(r[0][1], [10.0, 0.0]);
    assert_eq!(r[0][3], [0.0, 10.0]);
    assert!(after.starts_with(r#"{"type":"FeatureCollection","features":["#));
    assert!(after.contains(r#""name":"sq""#));
}

#[test]
fn a_selected_feature_is_deleted_with_the_delete_key_and_keys_need_the_pointer_over_the_map() {
    let (mut app, ctx) = app_with("");
    open(&mut app, "sq.geojson", &SQUARE);
    ready(&mut app, &ctx);
    tab_of(&mut app).draw.select_only(0);
    let frame = frame_of(&app);
    let key = |k: egui::Key, mods: egui::Modifiers| egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: mods };
    draw(&mut app, &ctx, vec![egui::Event::PointerMoved(frame.rect.center())]);
    // Ctrl+D duplicates, Delete removes.
    draw(&mut app, &ctx, vec![key(egui::Key::D, egui::Modifiers::COMMAND)]);
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(geojson::parse(&text_of(&app)).features.len(), 2);
    draw(&mut app, &ctx, vec![key(egui::Key::A, egui::Modifiers::COMMAND)]);
    assert_eq!(tab_of(&mut app).draw.selection.len(), 2);
    draw(&mut app, &ctx, vec![key(egui::Key::Delete, egui::Modifiers::NONE)]);
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(geojson::parse(&text_of(&app)).features.len(), 0);
    // The number keys pick tools.
    draw(&mut app, &ctx, vec![key(egui::Key::Num3, egui::Modifiers::NONE)]);
    assert_eq!(tab_of(&mut app).draw.tool, Tool::Polygon);
    draw(&mut app, &ctx, vec![key(egui::Key::Escape, egui::Modifiers::NONE)]);
    assert_eq!(tab_of(&mut app).draw.tool, Tool::Select);
}

#[test]
fn a_polygon_is_drawn_by_clicks_and_finished_with_enter() {
    let (mut app, ctx) = app_with("");
    open(&mut app, "empty.geojson", &[r#"{"type":"FeatureCollection","features":[]}"#]);
    ready(&mut app, &ctx);
    tab_of(&mut app).draw.tool = Tool::Polygon;
    let frame = frame_of(&app);
    for (lon, lat) in [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)] {
        click(&mut app, &ctx, frame.lon_lat_to_screen(lon, lat));
    }
    assert_eq!(tab_of(&mut app).draw.draft.len(), 3);
    assert_eq!(geojson::parse(&text_of(&app)).features.len(), 0, "nothing is written until it is finished");
    let enter = egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
    draw(&mut app, &ctx, vec![enter]);
    draw(&mut app, &ctx, Vec::new());
    let geo = geojson::parse(&text_of(&app));
    assert_eq!(geo.features.len(), 1, "{}", text_of(&app));
    let Some(crate::geojson::Shape::Polygon(r)) = geo.features[0].shapes.first() else { panic!() };
    assert_eq!(r[0].len(), 4);
    assert_eq!(r[0][0], r[0][3]);
}

#[test]
fn the_rectangle_and_circle_tools_drag_out_shapes() {
    let (mut app, ctx) = app_with("");
    open(&mut app, "empty.geojson", &[r#"{"type":"FeatureCollection","features":[]}"#]);
    ready(&mut app, &ctx);
    let frame = frame_of(&app);
    tab_of(&mut app).draw.tool = Tool::Rectangle;
    drag(&mut app, &ctx, frame.lon_lat_to_screen(-5.0, -5.0), frame.lon_lat_to_screen(5.0, 5.0));
    assert_eq!(geojson::parse(&text_of(&app)).features.len(), 1, "{}", text_of(&app));
    tab_of(&mut app).draw.tool = Tool::Circle;
    tab_of(&mut app).draw.sides = 16;
    tab_of(&mut app).draw.keep_circle = true;
    drag(&mut app, &ctx, frame.lon_lat_to_screen(20.0, 20.0), frame.lon_lat_to_screen(25.0, 20.0));
    let geo = geojson::parse(&text_of(&app));
    assert_eq!(geo.features.len(), 2);
    let Some(crate::geojson::Shape::Polygon(r)) = geo.features[1].shapes.first() else { panic!() };
    assert_eq!(r[0].len(), 17);
    assert!(geo.features[1].props.iter().any(|(k, _)| k == "radius"));
}

#[test]
fn the_editor_and_the_table_draw_and_edit_through_actions() {
    let (mut app, ctx) = app_with("");
    open(&mut app, "sq.geojson", &SQUARE);
    ready(&mut app, &ctx);
    tab_of(&mut app).draw.select_only(0);
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    assert!(tab_of(&mut app).table.is_some(), "the editor read the properties");
    tab_of(&mut app).page = Page::Table;
    draw(&mut app, &ctx, Vec::new());
    // A change from the table's side.
    let id = app.docs[app.active].id;
    let source = Limoniter::geo_source(&app.docs[app.active]).unwrap();
    let geo = geojson::parse(&source);
    let _ = id;
    let action = Action::SetProp { features: vec![0], key: "height".into(), literal: "12".into() };
    let after = run_action(app.doc(), &source, &geo, &action, 6).unwrap();
    assert_eq!(after, After::Keep);
    assert!(text_of(&app).contains(r#""height": 12"#), "{}", text_of(&app));
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    let table = tab_of(&mut app).table.clone().unwrap().1;
    assert_eq!(table.columns, ["name", "height"]);
}

#[test]
fn locked_features_keep_still_but_their_points_still_move_and_new_ones_come_from_the_middle_of_a_side() {
    let (mut app, ctx) = app_with("");
    open(&mut app, "sq.geojson", &SQUARE);
    ready(&mut app, &ctx);
    tab_of(&mut app).draw.select_only(0);
    tab_of(&mut app).draw.lock = true;
    draw(&mut app, &ctx, Vec::new());
    let before = text_of(&app);
    let frame = frame_of(&app);
    // Dragging the inside of the polygon doesn't move it.
    let inside = frame.lon_lat_to_screen(4.0, 6.0);
    drag(&mut app, &ctx, inside, inside + egui::vec2(60.0, 40.0));
    assert_eq!(text_of(&app), before, "a locked feature isn't moved");
    // Nor do the arrow keys, with the pointer over the map.
    let frame = frame_of(&app);
    draw(&mut app, &ctx, vec![egui::Event::PointerMoved(frame.rect.center())]);
    let key = |pressed| egui::Event::Key { key: egui::Key::ArrowRight, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE };
    draw(&mut app, &ctx, vec![key(true), key(false)]);
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(text_of(&app), before, "nor nudged");
    // A corner still moves.
    let frame = frame_of(&app);
    let corner = frame.lon_lat_to_screen(10.0, 10.0);
    drag(&mut app, &ctx, corner, corner + egui::vec2(-30.0, 20.0));
    let geo = geojson::parse(&text_of(&app));
    let Some(crate::geojson::Shape::Polygon(r)) = geo.features[0].shapes.first() else { panic!() };
    assert!(r[0][2][0] < 10.0 && r[0][2][1] < 10.0, "the corner moved: {:?}", r[0][2]);
    assert_eq!(r[0][0], [0.0, 0.0], "the rest stayed");
    assert_eq!(r[0].len(), 5);
    // And a new point is pulled out of the middle of the left side (the drag inside panned the map right and down,
    // so this side is well inside it).
    let frame = frame_of(&app);
    let middle = frame.lon_lat_to_screen(0.0, 5.0);
    assert!(frame.rect.shrink(20.0).contains(middle), "the side's middle is on the map");
    drag(&mut app, &ctx, middle, middle + egui::vec2(-30.0, 0.0));
    let geo = geojson::parse(&text_of(&app));
    let Some(crate::geojson::Shape::Polygon(r)) = geo.features[0].shapes.first() else { panic!() };
    assert_eq!(r[0].len(), 6, "a point was added: {:?}", r[0]);
    assert!(r[0][4][0] < 0.0, "between the last two corners, pulled left: {:?}", r[0][4]);
    // Unlocked, the same drag inside moves it.
    tab_of(&mut app).draw.lock = false;
    let before = text_of(&app);
    let frame = frame_of(&app);
    let inside = frame.lon_lat_to_screen(4.0, 6.0);
    drag(&mut app, &ctx, inside, inside + egui::vec2(60.0, 40.0));
    assert_ne!(text_of(&app), before, "unlocked, it moves");
}

#[test]
fn clear_all_leaves_an_empty_collection_and_one_undo_brings_everything_back() {
    let (mut app, ctx) = app_with("");
    open(&mut app, "two.geojson", &[r#"{"type":"FeatureCollection","name":"kept","features":["#, r#"{"type":"Feature","properties":{"name":"A"},"geometry":{"type":"Point","coordinates":[10,50]}},"#, r#"{"type":"Feature","properties":{"name":"B"},"geometry":{"type":"Point","coordinates":[11,51]}}"#, "]}"]);
    ready(&mut app, &ctx);
    let before = text_of(&app);
    let source = Limoniter::geo_source(&app.docs[app.active]).unwrap();
    let geo = geojson::parse(&source);
    run_action(app.doc(), &source, &geo, &Action::Delete((0..geo.features.len()).collect()), 6).unwrap();
    let after = text_of(&app);
    let geo = geojson::parse(&after);
    assert!(geo.features.is_empty() && geo.problems.is_empty(), "{after}");
    assert!(after.contains(r#""name":"kept""#), "the collection's own members stay: {after}");
    app.doc().text.undo();
    assert_eq!(text_of(&app), before, "one undo step");
}

#[test]
fn the_settings_file_round_trips_and_rejects_nonsense() {
    let p = GeoPrefs { places: 3, sides: 12, snap: false, lock: true, keep_circle: true, tolerance_m: 2.5, buffer_m: -40.0, angle: 90.0 };
    assert_eq!(GeoPrefs::parse(&p.text()), p);
    assert_eq!(GeoPrefs::parse("places=99\nsides=1\nnonsense\nsnap=maybe"), GeoPrefs { places: 12, sides: 3, snap: false, ..GeoPrefs::default() });
    assert_eq!(GeoPrefs::default().places, 6);
}

#[test]
fn the_place_search_is_only_made_while_online_services_are_on() {
    let mut host = GeoHost::default();
    host.searcher_for(false, || panic!("made while off"));
    assert!(host.searcher.is_none());
    let dir = std::env::temp_dir().join(format!("limoniter-host-search-{}", std::process::id()));
    struct Never;
    impl Fetch for Never {
        fn get(&self, _: &str, _: &str, _: Option<&str>) -> Result<crate::geo_tiles::Reply, String> {
            Err("tests never fetch".into())
        }
    }
    host.searcher_for(true, || Some(Searcher::new(Arc::new(Never), &dir)));
    assert!(host.searcher.is_some());
    host.searcher_for(false, || None);
    assert!(host.searcher.is_none() && host.search_tab.is_none());
}

#[test]
fn imported_features_are_added_in_one_undoable_change() {
    use crate::geo_formats::{Feat, G, P};
    let (mut app, ctx) = app_with("");
    open(&mut app, "places.geojson", &MAP);
    ready(&mut app, &ctx);
    let before = text_of(&app);
    let feats = vec![Feat::new(G::Point(P::xyz(8.5, 47.3, Some(400.0)))).with("name", "Zurich"), Feat::new(G::Line(vec![P::new(0.0, 0.0), P::new(1.0, 1.0)]))];
    let said = add_features(app.doc(), &feats, &["a note".to_string()]).unwrap();
    assert!(said.contains('2') && said.contains("a note"), "{said}");
    let after = text_of(&app);
    assert!(after.contains("Zurich") && after.contains("400"), "{after}");
    assert_eq!(geojson::parse(&after).features.len(), 3);
    assert!(after.contains(r#""name":"A""#), "the first feature is left as it was");
    app.doc().text.undo();
    assert_eq!(text_of(&app), before, "one Undo takes all of it back");
    // Something that isn't a collection says so.
    open(&mut app, "one.geojson", &[r#"{"type":"Point","coordinates":[1,2]}"#]);
    assert!(add_features(app.doc(), &feats, &[]).is_err());
}

#[test]
fn a_gpx_opens_as_a_map_in_a_new_unsaved_tab_and_the_file_is_untouched() {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("limoniter-geoio-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("run.gpx");
    let gpx = include_str!("../data/testmedia/sample.gpx");
    std::fs::write(&path, gpx).unwrap();
    let (mut app, ctx) = app_with("");
    assert!(app.open_as_map(&path));
    let doc = &app.docs[app.active];
    assert_eq!(doc.name(), "run.geojson");
    assert!(doc.path.is_none(), "unsaved: the original is not the file");
    assert!(doc.is_modified());
    assert_eq!(Limoniter::preview_kind(doc), Some(preview::Kind::GeoJson));
    let geo = geojson::parse(&text_of(&app));
    assert_eq!(geo.features.len(), 3, "two waypoints and a track");
    assert!(geo.problems.is_empty());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), gpx, "the file is not changed");
    // It draws, and the import window draws over it.
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    tab_of(&mut app).io.show_sample();
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    assert!(tab_of(&mut app).io.import_open());
    // A file that isn't a map is refused without a tab.
    let bad = dir.join("bad.gpx");
    std::fs::write(&bad, "not xml at all").unwrap();
    let tabs = app.docs.len();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(crate::geo_formats::import_files(vec![("bad.gpx".into(), b"not xml at all".to_vec())], &Default::default()).is_err());
    assert_eq!(app.docs.len(), tabs);
}
