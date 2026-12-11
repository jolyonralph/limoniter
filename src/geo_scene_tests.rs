use super::*;
use crate::geojson::parse;

fn big_line(n: usize) -> String {
    let coords: Vec<String> = (0..n).map(|i| format!("[{:.5},{:.5}]", f64::from(i as u32) * 0.0001, (f64::from(i as u32) * 0.37).sin() * 0.0001)).collect();
    format!(r#"{{"type":"Feature","geometry":{{"type":"LineString","coordinates":[{}]}}}}"#, coords.join(","))
}

#[test]
fn big_files_are_thinned_by_zoom_and_small_ones_left_alone() {
    let geo = parse(&big_line(100_000));
    let mut scene = Scene::new(&geo);
    let far = scene.at_zoom(3.2);
    let near = scene.at_zoom(17.5);
    let count = |p: &Projected| p.point_count();
    assert!(count(&far) < 50, "{}", count(&far));
    assert!(count(&near) > count(&far));
    assert!(count(&near) <= 100_000);
    // Cached: the same copy comes back.
    assert!(Arc::ptr_eq(&scene.at_zoom(3.9), &far));
    let small = parse(&big_line(100));
    let mut scene = Scene::new(&small);
    assert_eq!(scene.at_zoom(2.0).point_count(), 100);
}

#[test]
fn picking_prefers_points_and_lines_over_the_polygon_under_them() {
    let geo = parse(
        r#"{"type":"FeatureCollection","features":[
        {"type":"Feature","geometry":{"type":"Polygon","coordinates":[[[0,0],[10,0],[10,10],[0,10],[0,0]],[[4,4],[4,6],[6,6],[6,4],[4,4]]]}},
        {"type":"Feature","geometry":{"type":"Point","coordinates":[2,2]}},
        {"type":"Feature","geometry":{"type":"LineString","coordinates":[[0,8],[10,8]]}}]}"#,
    );
    let data = Projected::new(&geo);
    let at = |lon, lat| gm::world(lon, lat);
    let per_pixel = 1.0 / (256.0 * 2f64.powi(5));
    assert_eq!(pick(&data, at(2.0, 2.0), per_pixel, 6.0), Some(1));
    assert_eq!(pick(&data, at(5.0, 8.0), per_pixel, 6.0), Some(2));
    assert_eq!(pick(&data, at(8.0, 3.0), per_pixel, 6.0), Some(0));
    // In the hole: nothing.
    assert_eq!(pick(&data, at(5.0, 5.0), per_pixel, 3.0), None);
    assert_eq!(pick(&data, at(20.0, 5.0), per_pixel, 6.0), None);
}

#[test]
fn fitting_and_zooming_keep_things_in_view() {
    let (centre, zoom) = fit([-10.0, -5.0, 10.0, 5.0], 800.0, 600.0);
    let [lon, lat] = gm::lon_lat(centre);
    assert!(lon.abs() < 1e-9 && lat.abs() < 1e-9);
    // The box's width in pixels fits in the view.
    let pixels = (gm::world(10.0, 0.0)[0] - gm::world(-10.0, 0.0)[0]) * gm::TILE * 2f64.powf(zoom);
    assert!(pixels <= 800.0 && pixels > 400.0, "{pixels}");
    // A single place fits at a sensible zoom, not infinity.
    let (_, z) = fit([5.0, 5.0, 5.0, 5.0], 800.0, 600.0);
    assert!((0.0..=16.0).contains(&z));
    // The place under the mouse stays put.
    let c = [0.5, 0.5];
    let mouse = [100.0, -50.0];
    let under = |centre: P, zoom: f64| [centre[0] + mouse[0] / (gm::TILE * 2f64.powf(zoom)), centre[1] + mouse[1] / (gm::TILE * 2f64.powf(zoom))];
    let before = under(c, 4.0);
    let after = under(zoom_about(c, 4.0, 5.3, mouse), 5.3);
    assert!((before[0] - after[0]).abs() < 1e-12 && (before[1] - after[1]).abs() < 1e-12);
}

#[test]
fn fills_are_made_once_and_big_ones_refused() {
    let geo = parse(r#"{"type":"Polygon","coordinates":[[[0,0],[10,0],[10,10],[0,10],[0,0]]]}"#);
    let mut scene = Scene::new(&geo);
    let data = scene.at_zoom(3.0);
    let Part::Polygon(rings) = &data.features[0][0].part else { panic!() };
    let a = scene.fill(3.0, 0, 0, rings).unwrap();
    let b = scene.fill(3.4, 0, 0, rings).unwrap();
    assert!(Arc::ptr_eq(&a, &b));
    let n = MOST_FILL_POINTS + 10;
    let ring: Vec<P> = (0..=n).map(|i| [f64::from(i as u32), f64::from((i % 2) as u32)]).collect();
    assert!(scene.fill(3.0, 1, 0, &[ring]).is_none());
}

#[test]
fn vertices_are_found_by_nearness() {
    let geo = parse(
        r#"{"type":"FeatureCollection","features":[
        {"type":"Feature","geometry":{"type":"Polygon","coordinates":[[[0,0],[10,0],[10,10],[0,10],[0,0]],[[4,4],[4,6],[6,6],[6,4],[4,4]]]}},
        {"type":"Feature","geometry":{"type":"MultiPoint","coordinates":[[2,2],[3,3]]}}]}"#,
    );
    let data = Projected::new(&geo);
    let per_pixel = 1.0 / (256.0 * 2f64.powi(5));
    let near = |lon: f64, lat: f64| pick_vertex(&data, gm::world(lon, lat), per_pixel, 6.0);
    let hole = near(6.0, 4.0).unwrap();
    assert_eq!((hole.feature, hole.shape, hole.ring, hole.index), (0, 0, 1, 3));
    let second = near(3.0, 3.0).unwrap();
    assert_eq!((second.feature, second.shape, second.index), (1, 1, 0));
    assert_eq!(near(0.0, 0.0).unwrap().index, 0, "the closing position isn't offered");
    assert!(near(5.0, 5.0).is_none());
}

#[test]
fn features_are_laid_out_on_the_map_chosen_and_fit_there() {
    use crate::geo_proj::Projection;
    let geo = parse(r#"{"type":"Feature","geometry":{"type":"LineString","coordinates":[[0,75],[90,80],[180,70]]}}"#);
    for proj in [Projection::Mercator, Projection::Moon, Projection::Arctic, Projection::ArcticEsri] {
        let mut scene = Scene::with(&geo, proj);
        assert_eq!(scene.full.proj, proj);
        let full = scene.full.clone();
        let Part::Line(l) = &full.features[0][0].part else { panic!() };
        for (p, want) in l.iter().zip([[0.0, 75.0], [90.0, 80.0], [180.0, 70.0]]) {
            let back = proj.lon_lat(*p);
            assert!((back[0] - want[0]).abs() < 1e-6 && (back[1] - want[1]).abs() < 1e-6, "{proj:?} {back:?}");
        }
        // Thinned copies keep the map.
        assert_eq!(scene.at_zoom(3.0).proj, proj);
        // A fit holds the whole data in a view.
        let (centre, zoom) = fit_in(proj, geo.bbox.unwrap(), 800.0, 600.0);
        let scale = gm::TILE * 2f64.powf(zoom);
        for p in l {
            assert!(((p[0] - centre[0]) * scale).abs() <= 400.0 + 1.0 && ((p[1] - centre[1]) * scale).abs() <= 300.0 + 1.0, "{proj:?} {p:?} zoom {zoom}");
        }
    }
    // Picking works in each map's own square.
    let scene = Scene::with(&geo, Projection::Arctic);
    let Part::Line(l) = &scene.full.features[0][0].part else { panic!() };
    assert_eq!(pick(&scene.full, l[1], 1.0 / (256.0 * 32.0), 6.0), Some(0));
}
