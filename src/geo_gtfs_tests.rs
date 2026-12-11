use super::*;

fn feed(files: &[(&str, &str)]) -> Vec<u8> {
    let files: Vec<(String, Vec<u8>)> = files.iter().map(|(n, t)| (n.to_string(), t.as_bytes().to_vec())).collect();
    crate::geo_shp::zip_write(&files)
}

const STOPS: &str = "stop_id,stop_name,stop_lat,stop_lon,zone_id\nS1,\"Central, Platform 1\",51.5,-0.12,A\nS2,Park,51.52,-0.1,A\nS3,Nowhere,,,\n";
const SHAPES: &str = "shape_id,shape_pt_lat,shape_pt_lon,shape_pt_sequence\nsh1,51.52,-0.1,2\nsh1,51.5,-0.12,1\nsh1,51.53,-0.08,3\nsh2,10,10,1\n";
const TRIPS: &str = "route_id,service_id,trip_id,shape_id\nR1,w,t1,sh1\n";
const ROUTES: &str = "route_id,route_short_name,route_long_name,route_color\nR1,12,Central to Park,FF8800\n";

#[test]
fn stops_become_points_and_shapes_lines_in_order_with_the_routes_name_and_colour() {
    let got = read(&feed(&[("stops.txt", STOPS), ("shapes.txt", SHAPES), ("trips.txt", TRIPS), ("routes.txt", ROUTES)])).unwrap();
    let points: Vec<&Feat> = got.feats.iter().filter(|f| matches!(f.geom, Some(G::Point(_)))).collect();
    let lines: Vec<&Feat> = got.feats.iter().filter(|f| matches!(f.geom, Some(G::Line(_)))).collect();
    assert_eq!(points.len(), 2, "the stop with no position is left out");
    assert_eq!(points[0].props["name"], "Central, Platform 1");
    assert_eq!(points[0].geom, Some(G::Point(P::new(-0.12, 51.5))));
    assert_eq!(points[0].props["zone_id"], "A");
    // sh1 is put in sequence order, not file order; sh2 has one point and isn't a line.
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].geom, Some(G::Line(vec![P::new(-0.12, 51.5), P::new(-0.1, 51.52), P::new(-0.08, 51.53)])));
    assert_eq!(lines[0].props["name"], "12");
    assert_eq!(lines[0].props["stroke"], "#FF8800");
    assert!(got.notes.iter().any(|n| n.contains('1')), "the stop without a position is mentioned: {:?}", got.notes);
}

#[test]
fn a_feed_without_shapes_says_so_and_a_zip_of_something_else_is_not_a_feed() {
    let got = read(&feed(&[("stops.txt", STOPS)])).unwrap();
    assert_eq!(got.feats.len(), 2);
    assert!(got.notes.iter().any(|n| n.contains("shapes.txt")), "{:?}", got.notes);
    assert!(read(&feed(&[("stops.txt", "stop_id,stop_name\nA,B\n")])).is_err());
    assert!(!is_feed(&["readme.txt".to_string()]));
    assert!(is_feed(&["feed/stops.txt".to_string()]));
}

#[test]
fn the_importer_knows_a_feed_by_its_stops_and_opens_it_as_features() {
    let bytes = feed(&[("stops.txt", STOPS), ("shapes.txt", SHAPES)]);
    assert_eq!(crate::geo_formats::sniff("gtfs.zip", &bytes), Some(crate::geo_formats::Format::Gtfs));
    let got = crate::geo_formats::import_files(vec![("gtfs.zip".into(), bytes)], &Default::default()).unwrap();
    assert_eq!(got.feats.len(), 3);
    // A zip of a Shapefile or of nothing in particular still goes the old way.
    let other = feed(&[("readme.txt", "hello")]);
    assert_eq!(crate::geo_formats::sniff("x.zip", &other), Some(crate::geo_formats::Format::Shapefile));
}
