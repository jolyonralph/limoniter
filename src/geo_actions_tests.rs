use super::*;
use crate::geojson;

const FILE: &str = "{\"type\":\"FeatureCollection\",\"features\":[\n{\"type\":\"Feature\",\"properties\":{\"name\":\"a\"},\"geometry\":{\"type\":\"Polygon\",\"coordinates\":[[[0,0],[2,0],[2,2],[0,2],[0,0]]]}},\n{\"type\":\"Feature\",\"properties\":{\"name\":\"b\"},\"geometry\":{\"type\":\"Polygon\",\"coordinates\":[[[1,1],[3,1],[3,3],[1,3],[1,1]]]}},\n{\"type\":\"Feature\",\"properties\":{\"name\":\"l\"},\"geometry\":{\"type\":\"LineString\",\"coordinates\":[[10,10],[11,10],[12,11],[13,11]]}},\n{\"type\":\"Feature\",\"properties\":{},\"geometry\":{\"type\":\"MultiPoint\",\"coordinates\":[[20,20],[21,21]]}}\n]}\n";

fn run(op: Op, which: &[usize]) -> (String, After) {
    let geo = geojson::parse(FILE);
    let a = apply(FILE, &geo, &Action::Op(op, which.to_vec()), 6).unwrap();
    assert!(geojson::parse(&a.text).problems.is_empty(), "{}", a.text);
    (a.text, a.select)
}

fn kinds(text: &str) -> Vec<String> {
    geojson::parse(text).features.iter().map(|f| f.kind.clone()).collect()
}

#[test]
fn merge_union_intersection_difference() {
    let (t, s) = run(Op::Merge, &[0, 1]);
    assert_eq!(kinds(&t), ["MultiPolygon", "LineString", "MultiPoint"]);
    assert_eq!(s, After::Features(vec![0]));
    let (t, _) = run(Op::Union, &[0, 1]);
    assert_eq!(kinds(&t)[0], "Polygon");
    assert_eq!(geojson::parse(&t).features.len(), 3);
    let (t, _) = run(Op::Intersection, &[0, 1]);
    let g = geojson::parse(&t);
    assert_eq!(g.features[0].bbox, Some([1.0, 1.0, 2.0, 2.0]));
    let (t, _) = run(Op::Difference, &[0, 1]);
    assert_eq!(geojson::parse(&t).features[0].bbox, Some([0.0, 0.0, 2.0, 2.0]));
    // Properties of the first stay.
    assert_eq!(geojson::parse(&t).features[0].props[0].1, "a");
    let geo = geojson::parse(FILE);
    assert!(apply(FILE, &geo, &Action::Op(Op::Union, vec![0, 2]), 6).is_err());
    assert!(apply(FILE, &geo, &Action::Op(Op::Merge, vec![0]), 6).is_err());
}

#[test]
fn buffer_in_metres() {
    let (t, _) = run(Op::Buffer(1000.0), &[3]);
    let g = geojson::parse(&t);
    assert_eq!(g.features[3].kind, "MultiPolygon");
    let b = g.features[3].bbox.unwrap();
    assert!(b[0] < 20.0 && b[2] > 21.0);
}

#[test]
fn split_and_explode() {
    let (t, s) = run(Op::Split(2, 0, 1), &[2]);
    assert_eq!(kinds(&t), ["Polygon", "Polygon", "LineString", "LineString", "MultiPoint"]);
    assert_eq!(s, After::Features(vec![2, 3]));
    let geo = geojson::parse(FILE);
    assert!(apply(FILE, &geo, &Action::Op(Op::Split(2, 0, 0), vec![2]), 6).is_err());
    let (t, _) = run(Op::Explode, &[3]);
    assert_eq!(kinds(&t), ["Polygon", "Polygon", "LineString", "Point", "Point"]);
    assert!(apply(FILE, &geo, &Action::Op(Op::Explode, vec![0]), 6).is_err());
}

#[test]
fn each_feature_operations() {
    let (t, _) = run(Op::PolygonToLine, &[0, 1]);
    assert_eq!(kinds(&t)[..2], ["LineString", "LineString"]);
    let geo = geojson::parse(FILE);
    assert!(apply(FILE, &geo, &Action::Op(Op::LineToPolygon, vec![0, 1]), 6).is_err(), "polygons have nothing to close");
    let (t3, _) = run(Op::LineToPolygon, &[2]);
    assert_eq!(kinds(&t3)[2], "Polygon");
    let (t, _) = run(Op::ToPoints, &[0]);
    assert_eq!(kinds(&t)[0], "MultiPoint");
    let (t, _) = run(Op::Reverse, &[2]);
    let Shape::Line(l) = &geojson::parse(&t).features[2].shapes[0] else { panic!() };
    assert_eq!(l[0], [13.0, 11.0]);
    let (t, _) = run(Op::Simplify(100_000.0), &[2]);
    let Shape::Line(l) = &geojson::parse(&t).features[2].shapes[0] else { panic!() };
    assert!(l.len() < 4);
}

#[test]
fn creating_operations_append() {
    let (t, s) = run(Op::ConvexHull, &[0, 1]);
    let g = geojson::parse(&t);
    assert_eq!(g.features.len(), 5);
    assert_eq!(s, After::Last(1));
    assert_eq!(g.features[4].bbox, Some([0.0, 0.0, 3.0, 3.0]));
    let (t, s) = run(Op::Centroid, &[0, 2]);
    assert_eq!(geojson::parse(&t).features.len(), 6);
    assert_eq!(s, After::Last(2));
    let (t, _) = run(Op::BoxPolygon, &[2]);
    assert_eq!(geojson::parse(&t).features[4].bbox, Some([10.0, 10.0, 13.0, 11.0]));
}

#[test]
fn moving_rotating_rounding_deleting_duplicating() {
    let geo = geojson::parse(FILE);
    let by = [0.001, 0.0];
    let a = apply(FILE, &geo, &Action::Move { features: vec![3], by }, 6).unwrap();
    let Shape::Point(p) = &geojson::parse(&a.text).features[3].shapes[0] else { panic!() };
    assert!(p[0] > 20.0);
    let r = apply(FILE, &geo, &Action::Op(Op::Rotate(90.0), vec![2]), 6).unwrap();
    let b = geojson::parse(&r.text).features[2].bbox.unwrap();
    assert!(b[3] - b[1] > b[2] - b[0] - 0.5, "{b:?}: wide became tall-ish");
    let g2 = geojson::parse(&a.text);
    let rd = apply(&a.text, &g2, &Action::Op(Op::Round(0), vec![3]), 6).unwrap();
    assert!(rd.text.contains("[20,20]"), "{}", rd.text);
    let d = apply(FILE, &geo, &Action::Delete(vec![0, 2]), 6).unwrap();
    assert_eq!(kinds(&d.text), ["Polygon", "MultiPoint"]);
    assert_eq!(d.select, After::Clear);
    let dup = apply(FILE, &geo, &Action::Duplicate(vec![0, 2]), 6).unwrap();
    assert_eq!(kinds(&dup.text).len(), 6);
    assert_eq!(dup.select, After::Features(vec![1, 4]));
    assert_eq!(geojson::parse(&dup.text).features[1].props, geojson::parse(&dup.text).features[0].props);
}

#[test]
fn drawing_adds_and_vertex_actions_edit() {
    let geo = geojson::parse(FILE);
    let a = apply(FILE, &geo, &Action::Add(vec![(Geom::Point([5.0, 5.0]), Vec::new())]), 6).unwrap();
    assert_eq!(geojson::parse(&a.text).features.len(), 5);
    assert_eq!(a.select, After::Last(1));
    let m = apply(FILE, &geo, &Action::MoveVertex { feature: 2, shape: 0, ring: 0, index: 0, to: [9.0, 9.0] }, 6).unwrap();
    assert!(m.text.contains("[9,9]") || m.text.contains("[9, 9]"));
    let i = apply(FILE, &geo, &Action::InsertVertex { feature: 2, shape: 0, ring: 0, after: 0, at: [10.5, 10.0] }, 6).unwrap();
    assert!(i.text.contains("[10,10], [10.5, 10]") || i.text.contains("[10,10],[10.5, 10]"), "{}", i.text);
    let v = apply(FILE, &geo, &Action::DeleteVertex { feature: 2, shape: 0, ring: 0, index: 3 }, 6).unwrap();
    assert!(!v.text.contains("[13,11]"));
    let h = apply(FILE, &geo, &Action::AddHole { feature: 0, shape: 0, ring: vec![[0.5, 0.5], [1.0, 0.5], [1.0, 1.0]] }, 6).unwrap();
    let hole = geojson::parse(&h.text);
    let Shape::Polygon(r) = &hole.features[0].shapes[0] else { panic!() };
    assert_eq!(r.len(), 2);
    let back = apply(&h.text, &hole, &Action::RemoveHole { feature: 0, shape: 0, ring: 1 }, 6).unwrap();
    assert_eq!(back.text, FILE);
}

#[test]
fn property_actions_and_replacing_a_feature() {
    let geo = geojson::parse(FILE);
    let set = apply(FILE, &geo, &Action::SetProp { features: vec![0, 1], key: "k".into(), literal: "5".into() }, 6).unwrap();
    let g = geojson::parse(&set.text);
    assert!(g.features[..2].iter().all(|f| f.props.iter().any(|(k, v)| k == "k" && v == "5")));
    let ren = apply(&set.text, &g, &Action::RenameProp { features: vec![0, 1], key: "k".into(), to: "j".into() }, 6).unwrap();
    assert!(ren.text.contains("\"j\":5") || ren.text.contains("\"j\": 5"));
    let g = geojson::parse(&ren.text);
    let del = apply(&ren.text, &g, &Action::RemoveProp { features: vec![0, 1], key: "j".into() }, 6).unwrap();
    assert_eq!(del.text, FILE);
    let id = apply(FILE, &geo, &Action::SetId { feature: 3, literal: "\"x\"".into() }, 6).unwrap();
    assert!(id.text.contains("\"id\": \"x\""));
    let rep = apply(FILE, &geo, &Action::ReplaceFeature { feature: 3, text: "{\"type\":\"Feature\",\"properties\":{},\"geometry\":null}".into() }, 6).unwrap();
    assert_eq!(geojson::parse(&rep.text).features.len(), 4);
}

const CUT: &str = "{\"type\":\"FeatureCollection\",\"features\":[\n{\"type\":\"Feature\",\"properties\":{\"name\":\"sq\"},\"geometry\":{\"type\":\"Polygon\",\"coordinates\":[[[0,0],[10,0],[10,10],[0,10],[0,0]]]}},\n{\"type\":\"Feature\",\"properties\":{\"name\":\"far\"},\"geometry\":{\"type\":\"Polygon\",\"coordinates\":[[[30,0],[40,0],[40,10],[30,10],[30,0]]]}},\n{\"type\":\"Feature\",\"properties\":{\"name\":\"ring\"},\"geometry\":{\"type\":\"Polygon\",\"coordinates\":[[[100,0],[110,0],[110,10],[100,10],[100,0]],[[103,3],[103,7],[107,7],[107,3],[103,3]]]}}\n]}\n";

fn area(ring: &[Pos]) -> f64 {
    ring.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum::<f64>().abs() / 2.0
}

#[test]
fn a_polygon_is_split_by_a_line_drawn_across_it_and_keeps_its_properties() {
    let geo = geojson::parse(CUT);
    // A line from outside the square straight down through the middle, past both edges.
    let a = apply(CUT, &geo, &Action::Op(Op::SplitPolygon(vec![[5.0, -3.0], [5.0, 13.0]]), vec![0]), 6).unwrap();
    let g = geojson::parse(&a.text);
    assert_eq!(g.features.len(), 4, "the square became two features: {}", a.text);
    let halves: Vec<f64> = g.features[..2].iter().map(|f| match &f.shapes[0] {
        Shape::Polygon(r) => area(&r[0]),
        _ => panic!(),
    }).collect();
    assert!((halves[0] - 50.0).abs() < 1e-6 && (halves[1] - 50.0).abs() < 1e-6, "{halves:?}");
    assert!(g.features[..2].iter().all(|f| f.props.iter().any(|(k, v)| k == "name" && v.contains("sq"))), "both keep the name");
    assert_eq!(g.features[2].props.iter().find(|(k, _)| k == "name").map(|(_, v)| v.as_str()), Some("far"), "others untouched");
    assert_eq!(a.select, After::Clear);
}

#[test]
fn a_bent_cut_makes_two_pieces_whose_areas_add_up_and_a_hole_goes_with_its_piece() {
    let geo = geojson::parse(CUT);
    // A cut with a bend: down from the top, then across to the right edge.
    let cut = vec![[4.0, 12.0], [4.0, 5.0], [12.0, 5.0]];
    let a = apply(CUT, &geo, &Action::Op(Op::SplitPolygon(cut), vec![0]), 6).unwrap();
    let g = geojson::parse(&a.text);
    let areas: Vec<f64> = g.features[..2].iter().map(|f| match &f.shapes[0] {
        Shape::Polygon(r) => area(&r[0]),
        _ => panic!(),
    }).collect();
    assert!((areas[0] + areas[1] - 100.0).abs() < 1e-6, "{areas:?}");
    let mut sorted = areas.clone();
    sorted.sort_by(f64::total_cmp);
    assert!((sorted[0] - 30.0).abs() < 1e-6 && (sorted[1] - 70.0).abs() < 1e-6, "the corner past the bend is 6 by 5, the rest is what is left: {areas:?}");
    // A polygon with a hole cut straight across the hole: the hole is cut as well, so no piece has a hole left.
    let a = apply(CUT, &geo, &Action::Op(Op::SplitPolygon(vec![[105.0, -1.0], [105.0, 11.0]]), vec![2]), 6).unwrap();
    let g = geojson::parse(&a.text);
    assert_eq!(g.features.len(), 4, "{}", a.text);
    let total: f64 = g.features[2..].iter().map(|f| match &f.shapes[0] {
        Shape::Polygon(r) => area(&r[0]) - r[1..].iter().map(|h| area(h)).sum::<f64>(),
        _ => panic!(),
    }).sum();
    assert!((total - (100.0 - 16.0)).abs() < 1e-6, "{total}");
    // A line that misses the polygon cuts nothing, and says so.
    assert!(apply(CUT, &geo, &Action::Op(Op::SplitPolygon(vec![[50.0, -1.0], [50.0, 11.0]]), vec![0]), 6).is_err());
    // A line of no length is no cut.
    assert!(apply(CUT, &geo, &Action::Op(Op::SplitPolygon(vec![[5.0, 5.0], [5.0, 5.0]]), vec![0]), 6).is_err());
}

#[test]
fn a_multipolygon_split_stays_one_feature_of_more_parts() {
    let text = "{\"type\":\"Feature\",\"properties\":{},\"geometry\":{\"type\":\"MultiPolygon\",\"coordinates\":[[[[0,0],[10,0],[10,10],[0,10],[0,0]]],[[[30,0],[40,0],[40,10],[30,10],[30,0]]]]}}";
    let geo = geojson::parse(text);
    let a = apply(text, &geo, &Action::Op(Op::SplitPolygon(vec![[5.0, -3.0], [5.0, 13.0]]), vec![0]), 6).unwrap();
    let g = geojson::parse(&a.text);
    assert_eq!(g.features.len(), 1);
    assert_eq!(g.features[0].shapes.len(), 3, "the near square is two parts now and the far one is as it was");
}

#[test]
fn moving_and_turning_are_done_on_the_map_that_is_shown() {
    use crate::geo_proj::Projection;
    let geo = geojson::parse(FILE);
    // On the Arctic map a turn about the box's middle keeps every distance from it, as it looks on that map.
    let proj = Projection::Arctic;
    let line = "{\"type\":\"Feature\",\"properties\":{},\"geometry\":{\"type\":\"LineString\",\"coordinates\":[[0,75],[0,80],[0,85]]}}";
    let g = geojson::parse(line);
    let turned = apply_in(line, &g, &Action::Op(Op::Rotate(90.0), vec![0]), 8, proj).unwrap();
    let Shape::Line(pts) = &geojson::parse(&turned.text).features[0].shapes[0] else { panic!() };
    let world: Vec<[f64; 2]> = pts.iter().map(|p| proj.world(p[0], p[1])).collect();
    let before: Vec<[f64; 2]> = [[0.0, 75.0], [0.0, 80.0], [0.0, 85.0]].iter().map(|p| proj.world(p[0], p[1])).collect();
    let d = |a: [f64; 2], b: [f64; 2]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
    assert!((d(world[0], world[2]) - d(before[0], before[2])).abs() < 1e-7, "length kept on the map");
    // The line ran along the 0 meridian, down the screen; turned a quarter it runs across the screen.
    assert!((world[0][1] - world[2][1]).abs() < 1e-6 && (world[0][0] - world[2][0]).abs() > 0.01, "{world:?}");
    // Moving by the same share of the map's square moves things by the same on the screen on any map.
    let by = [0.01, 0.02];
    for proj in [Projection::Mercator, Projection::Moon, Projection::Antarctic, Projection::ArcticEsri] {
        let m = apply_in(FILE, &geo, &Action::Move { features: vec![3], by }, 9, proj).unwrap();
        let Shape::Point(p) = &geojson::parse(&m.text).features[3].shapes[0] else { panic!() };
        let (a, b) = (proj.world(20.0, 20.0), proj.world(p[0], p[1]));
        assert!((b[0] - a[0] - 0.01).abs() < 1e-7 && (b[1] - a[1] - 0.02).abs() < 1e-7, "{proj:?}");
    }
}

#[test]
fn a_line_is_extended_and_a_vertex_gets_an_altitude_through_actions() {
    let geo = geojson::parse(FILE);
    let a = apply(FILE, &geo, &Action::ExtendLine { feature: 2, shape: 0, at_start: false, to: [14.0, 12.0] }, 6).unwrap();
    let Shape::Line(l) = &geojson::parse(&a.text).features[2].shapes[0] else { panic!() };
    assert_eq!(l.len(), 5);
    assert_eq!(l[4], [14.0, 12.0]);
    let b = apply(FILE, &geo, &Action::ExtendLine { feature: 2, shape: 0, at_start: true, to: [9.0, 9.0] }, 6).unwrap();
    let Shape::Line(l) = &geojson::parse(&b.text).features[2].shapes[0] else { panic!() };
    assert_eq!(l[0], [9.0, 9.0]);
    assert_eq!(l[1], [10.0, 10.0]);
    let c = apply(FILE, &geo, &Action::SetAltitude { feature: 2, shape: 0, ring: 0, index: 1, altitude: Some(250.0) }, 6).unwrap();
    assert!(c.text.contains("[11,10,250]"), "{}", c.text);
    let d = apply(&c.text, &geojson::parse(&c.text), &Action::SetAltitude { feature: 2, shape: 0, ring: 0, index: 1, altitude: None }, 6).unwrap();
    assert_eq!(d.text, FILE);
    assert!(apply(FILE, &geo, &Action::ExtendLine { feature: 0, shape: 0, at_start: false, to: [1.0, 1.0] }, 6).is_err(), "a polygon isn't a line");
}

#[test]
fn lengths_on_the_moon_are_the_moons() {
    use crate::geo_proj::Projection;
    let line = "{\"type\":\"Feature\",\"properties\":{},\"geometry\":{\"type\":\"Point\",\"coordinates\":[0,0]}}";
    let g = geojson::parse(line);
    // A buffer of 100 km round a point: on the Moon it spans more degrees than on the Earth.
    let width = |proj| {
        let a = apply_in(line, &g, &Action::Op(Op::Buffer(100_000.0), vec![0]), 6, proj).unwrap();
        geojson::parse(&a.text).features[0].bbox.unwrap()[2]
    };
    let (earth, moon) = (width(Projection::Mercator), width(Projection::Moon));
    assert!((earth - 0.9).abs() < 0.05, "{earth}: about 0.9 degrees of longitude on the Earth");
    assert!((moon / earth - 6_371_008.8 / 1_737_000.0).abs() < 0.05, "{moon} {earth}");
    crate::geo_calc::set_radius(crate::geo_calc::EARTH_RADIUS);
}
