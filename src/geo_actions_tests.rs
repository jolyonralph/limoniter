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
