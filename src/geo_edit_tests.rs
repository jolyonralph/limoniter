use super::*;
use crate::geojson;

const FILE: &str = "{\n  \"type\": \"FeatureCollection\",\n  \"features\": [\n    {\n      \"type\": \"Feature\",\n      \"properties\": {\"name\": \"A\"},\n      \"geometry\": {\"type\": \"LineString\", \"coordinates\": [\n        [10, 50],\n        [11, 51, 100],\n        [12, 50]\n      ]}\n    },\n    {\"type\": \"Feature\", \"properties\": {}, \"geometry\": {\"type\": \"Polygon\", \"coordinates\": [[[0, 0], [4, 0], [4, 4], [0, 4], [0, 0]]]}},\n    {\"type\": \"Feature\", \"properties\": {}, \"geometry\": {\"type\": \"Point\", \"coordinates\": [5, 5]}}\n  ]\n}\n";

fn geo(text: &str) -> geojson::Geo {
    let g = geojson::parse(text);
    assert!(g.problems.is_empty(), "{:?}\n{text}", g.problems);
    g
}

#[test]
fn numbers_keep_few_places() {
    assert_eq!(fmt_num(1.5, 6), "1.5");
    assert_eq!(fmt_num(10.0, 6), "10");
    assert_eq!(fmt_num(-0.0000001, 6), "0");
    assert_eq!(fmt_num(1.23456789, 6), "1.234568");
    assert_eq!(fmt_num(1.23456789, 2), "1.23");
}

#[test]
fn moving_a_vertex_changes_two_numbers_and_nothing_else() {
    let g = geo(FILE);
    let new = move_vertex(FILE, &g.features[0], 0, 0, 1, [11.5, 51.25], 6).unwrap();
    assert!(new.contains("[11.5, 51.25, 100]"), "the altitude stays");
    let e = je::minimal(FILE, &new);
    assert!(e.end - e.start < 12, "only the numbers: {e:?}");
    assert_eq!(geo(&new).features[0].shapes[0], Shape::Line(vec![[10.0, 50.0], [11.5, 51.25], [12.0, 50.0]]));
}

#[test]
fn moving_a_rings_first_corner_moves_its_closing_one() {
    let g = geo(FILE);
    let new = move_vertex(FILE, &g.features[1], 0, 0, 0, [-1.0, -1.0], 6).unwrap();
    let Shape::Polygon(r) = &geo(&new).features[1].shapes[0] else { panic!() };
    assert_eq!(r[0][0], [-1.0, -1.0]);
    assert_eq!(r[0][4], [-1.0, -1.0]);
}

#[test]
fn adding_a_vertex_keeps_the_layout() {
    let g = geo(FILE);
    let new = insert_vertex(FILE, &g.features[0], 0, 0, 0, [10.5, 50.5], 6).unwrap();
    assert!(new.contains("[10, 50],\n        [10.5, 50.5],\n        [11, 51, 100]"), "{new}");
    assert_eq!(geo(&new).features[0].shapes[0], Shape::Line(vec![[10.0, 50.0], [10.5, 50.5], [11.0, 51.0], [12.0, 50.0]]));
    // After the last in a one-line ring.
    let new = insert_vertex(FILE, &g.features[1], 0, 0, 1, [4.0, -1.0], 6).unwrap();
    let Shape::Polygon(r) = &geo(&new).features[1].shapes[0] else { panic!() };
    assert_eq!(r[0][2], [4.0, -1.0]);
    assert_eq!(r[0].len(), 6);
}

#[test]
fn deleting_a_vertex_and_its_limits() {
    let g = geo(FILE);
    let new = delete_vertex(FILE, &g.features[0], 0, 0, 1).unwrap();
    assert_eq!(geo(&new).features[0].shapes[0], Shape::Line(vec![[10.0, 50.0], [12.0, 50.0]]));
    assert!(delete_vertex(&new, &geo(&new).features[0], 0, 0, 0).is_err(), "a line keeps two");
    let first = delete_vertex(FILE, &g.features[0], 0, 0, 0).unwrap();
    assert_eq!(geo(&first).features[0].shapes[0], Shape::Line(vec![[11.0, 51.0], [12.0, 50.0]]));
    let last = delete_vertex(FILE, &g.features[0], 0, 0, 2).unwrap();
    assert_eq!(geo(&last).features[0].shapes[0], Shape::Line(vec![[10.0, 50.0], [11.0, 51.0]]));
    // A ring's first corner: the ring stays closed.
    let ring = delete_vertex(FILE, &g.features[1], 0, 0, 0).unwrap();
    let Shape::Polygon(r) = &geo(&ring).features[1].shapes[0] else { panic!() };
    assert_eq!(r[0].len(), 4);
    assert_eq!(r[0][0], [4.0, 0.0]);
    assert_eq!(r[0][3], [4.0, 0.0]);
    assert!(delete_vertex(&ring, &geo(&ring).features[1], 0, 0, 0).is_err(), "three corners at least");
}

#[test]
fn features_are_added_laid_out_like_the_last() {
    let items = vec![(Geom::Point([1.0, 2.0]), vec![("name".to_string(), "\"X\"".to_string())])];
    let new = append_features(FILE, &items, 6).unwrap();
    assert_eq!(geo(&new).features.len(), 4);
    assert_eq!(geo(&new).features[3].props, vec![("name".to_string(), "X".to_string())]);
    // The last was one line, so is the new one.
    assert!(new.contains("},\n    {\"type\": \"Feature\", \"properties\": {\"name\": \"X\"}, \"geometry\": {\"type\": \"Point\", \"coordinates\": [1, 2]}}\n  ]"), "{new}");
    // Into a multi-line collection and an empty one.
    let multi = "{\n  \"type\": \"FeatureCollection\",\n  \"features\": [\n    {\n      \"type\": \"Feature\",\n      \"properties\": {},\n      \"geometry\": {\"type\": \"Point\", \"coordinates\": [0, 0]}\n    }\n  ]\n}\n";
    let new = append_features(multi, &items, 6).unwrap();
    assert!(new.contains("    },\n    {\n      \"type\": \"Feature\",\n      \"properties\": {\n        \"name\": \"X\"\n      },"), "{new}");
    assert_eq!(geo(&new).features.len(), 2);
    for empty in ["{\"type\":\"FeatureCollection\",\"features\":[]}", "{\n  \"type\": \"FeatureCollection\",\n  \"features\": []\n}\n"] {
        let new = append_features(empty, &items, 6).unwrap();
        assert_eq!(geo(&new).features.len(), 1, "{new}");
        let two = append_features(&new, &items, 6).unwrap();
        assert_eq!(geo(&two).features.len(), 2, "{two}");
    }
    let three = append_features("{\"type\":\"FeatureCollection\",\"features\":[]}", &[items[0].clone(), items[0].clone(), items[0].clone()], 6).unwrap();
    assert_eq!(geo(&three).features.len(), 3);
    assert!(append_features("{\"type\":\"Point\",\"coordinates\":[1,2]}", &items, 6).is_err());
}

#[test]
fn deleting_and_duplicating_features() {
    let g = geo(FILE);
    let starts: Vec<usize> = g.features.iter().map(|f| f.span.bytes.start).collect();
    let new = delete_features(FILE, &starts[1..]).unwrap();
    assert_eq!(geo(&new).features.len(), 1);
    let all = delete_features(FILE, &starts).unwrap();
    assert_eq!(geo(&all).features.len(), 0);
    let two = delete_features(FILE, &[starts[0], starts[2]]).unwrap();
    assert_eq!(geo(&two).features.len(), 1);
    let dup = duplicate_features(FILE, &[starts[1], starts[2]]).unwrap();
    let d = geo(&dup);
    assert_eq!(d.features.len(), 5);
    assert_eq!(d.features[1].shapes, d.features[2].shapes);
    assert_eq!(d.features[3].shapes, d.features[4].shapes);
}

#[test]
fn transforming_every_position() {
    let g = geo(FILE);
    let refs: Vec<&Feature> = g.features.iter().collect();
    let new = transform_features(FILE, &refs, &|p| [p[0] + 1.0, p[1] - 1.0], 6).unwrap();
    let n = geo(&new);
    assert_eq!(n.features[2].shapes[0], Shape::Point([6.0, 4.0]));
    let Shape::Polygon(r) = &n.features[1].shapes[0] else { panic!() };
    assert_eq!(r[0][0], [1.0, -1.0]);
    assert_eq!(r[0][4], [1.0, -1.0]);
}

#[test]
fn geometry_replacement_and_splitting_into_copies() {
    let g = geo(FILE);
    let start = g.features[0].span.bytes.start;
    let parts = vec![Geom::Line(vec![[10.0, 50.0], [11.0, 51.0]]), Geom::Line(vec![[11.0, 51.0], [12.0, 50.0]])];
    let new = replace_feature_with(FILE, start, &parts, 6).unwrap();
    let n = geo(&new);
    assert_eq!(n.features.len(), 4);
    assert_eq!(n.features[0].props, n.features[1].props);
    assert_eq!(Geom::of(&n.features[0]), Some(parts[0].clone()));
    assert_eq!(Geom::of(&n.features[1]), Some(parts[1].clone()));
    let one = replace_geometry(FILE, g.features[2].span.bytes.start, &Geom::Point([9.0, 9.0]), 6).unwrap();
    assert_eq!(geo(&one).features[2].shapes[0], Shape::Point([9.0, 9.0]));
}

#[test]
fn holes_come_and_go() {
    let g = geo(FILE);
    let new = add_hole(FILE, &g.features[1], 0, &[[1.0, 1.0], [2.0, 1.0], [2.0, 2.0], [1.0, 2.0]], 6).unwrap();
    let Shape::Polygon(r) = &geo(&new).features[1].shapes[0] else { panic!() };
    assert_eq!(r.len(), 2);
    assert_eq!(r[1].len(), 5);
    let back = remove_ring(&new, &geo(&new).features[1], 0, 1).unwrap();
    let Shape::Polygon(r) = &geo(&back).features[1].shapes[0] else { panic!() };
    assert_eq!(r.len(), 1);
    assert!(remove_ring(&new, &geo(&new).features[1], 0, 0).is_err());
    assert!(add_hole(FILE, &g.features[0], 0, &[[1.0, 1.0]], 6).is_err());
}

#[test]
fn properties_are_set_renamed_and_removed() {
    let g = geo(FILE);
    let (a, b) = (g.features[0].span.bytes.start, g.features[2].span.bytes.start);
    let p = |k: &str| vec!["properties".to_string(), k.to_string()];
    let new = set_member(FILE, a, &p("name"), "\"B\"").unwrap();
    assert_eq!(geo(&new).features[0].props, vec![("name".into(), "B".into())]);
    let new = set_member(&new, a, &p("height"), "12").unwrap();
    assert_eq!(geo(&new).features[0].props.len(), 2);
    let new = rename_member(&new, a, &p("height"), "h").unwrap();
    assert!(new.contains("\"h\": 12"));
    assert!(rename_member(&new, a, &p("h"), "name").is_err());
    let new = remove_member(&new, a, &p("h")).unwrap();
    assert_eq!(geo(&new).features[0].props.len(), 1);
    // An empty object gets its first one; a missing "properties" is made.
    let b2 = geo(&new).features[2].span.bytes.start;
    let new = set_member(&new, b2, &p("x"), "1").unwrap();
    assert_eq!(geo(&new).features[2].props, vec![("x".into(), "1".into())]);
    let bare = "{\"type\":\"FeatureCollection\",\"features\":[{\"type\":\"Feature\",\"geometry\":{\"type\":\"Point\",\"coordinates\":[1,2]}}]}";
    let s = geo(bare).features[0].span.bytes.start;
    let new = set_member(bare, s, &p("a"), "true").unwrap();
    assert_eq!(geo(&new).features[0].props, vec![("a".into(), "true".into())]);
    let new = set_member(&new, s, &["id".to_string()], "7").unwrap();
    assert!(new.contains("\"id\": 7"));
    let _ = b;
}

#[test]
fn raw_json_of_a_feature_is_replaced_whole() {
    let g = geo(FILE);
    let s = g.features[2].span.bytes.start;
    let t = feature_text(FILE, s).unwrap();
    assert!(t.starts_with('{') && t.ends_with('}'));
    let new = replace_feature_text(FILE, s, "{\"type\":\"Feature\",\"properties\":{\"z\":1},\"geometry\":null}").unwrap();
    assert_eq!(geo(&new).features[2].props.len(), 1);
    assert!(replace_feature_text(FILE, s, "{broken").is_err());
    assert!(replace_feature_text(FILE, s, "[1]").is_err());
}

#[test]
fn parts_the_map_cannot_read_are_not_guessed_at() {
    let text = "{\"type\":\"FeatureCollection\",\"features\":[{\"type\":\"Feature\",\"properties\":{},\"geometry\":{\"type\":\"LineString\",\"coordinates\":[[1,2],[\"x\",3],[3,4],[5,6]]}}]}";
    let g = geojson::parse(text);
    assert!(move_vertex(text, &g.features[0], 0, 0, 0, [0.0, 0.0], 6).is_err());
}

#[test]
fn an_edit_through_a_buffer_is_one_undo_step() {
    let mut buf = crate::text_buffer::TextBuffer::default();
    buf.set_content(FILE.trim_end_matches('\n').split('\n').map(str::to_string).collect());
    let old = buf.all_lines().join("\n");
    let g = geo(&old);
    let new = move_vertex(&old, &g.features[0], 0, 0, 0, [10.5, 50.5], 6).unwrap();
    assert!(put_in_buffer(&mut buf, &old, &new));
    assert_eq!(buf.all_lines().join("\n"), new);
    buf.undo();
    assert_eq!(buf.all_lines().join("\n"), old);
}

const WITH_COMMENTS: &str = "// Walks near Berlin: edit freely.\n{\n  \"type\": \"FeatureCollection\", // the usual\n  \"features\": [\n    /* the route */\n    {\"type\": \"Feature\", \"properties\": {\"name\": \"A\"}, // its name\n     \"geometry\": {\"type\": \"LineString\", \"coordinates\": [\n       [10, 50], // start\n       [11, 51],\n       [12, 50] // end\n     ]}},\n    {\"type\": \"Feature\", \"properties\": {}, \"geometry\": {\"type\": \"Polygon\", \"coordinates\": [[[0, 0], [4, 0], [4, 4], [0, 4], [0, 0]]]}} // a square\n  ]\n}\n";

#[test]
fn a_line_is_carried_on_from_its_end_or_its_start_in_the_same_layout() {
    let g = geo(FILE);
    let end = extend_line(FILE, &g.features[0], 0, false, [13.0, 51.0], 6).unwrap();
    assert_eq!(geo(&end).features[0].shapes[0], Shape::Line(vec![[10.0, 50.0], [11.0, 51.0], [12.0, 50.0], [13.0, 51.0]]));
    assert!(end.contains("[12, 50],\n        [13, 51]"), "laid out like the others: {end}");
    let start = extend_line(FILE, &g.features[0], 0, true, [9.0, 49.0], 6).unwrap();
    assert_eq!(geo(&start).features[0].shapes[0], Shape::Line(vec![[9.0, 49.0], [10.0, 50.0], [11.0, 51.0], [12.0, 50.0]]));
    assert!(start.contains("[9, 49],\n        [10, 50]"), "{start}");
    // Only a line can be extended.
    assert!(extend_line(FILE, &g.features[1], 0, false, [1.0, 1.0], 6).is_err());
    assert!(extend_line(FILE, &g.features[2], 0, true, [1.0, 1.0], 6).is_err());
}

#[test]
fn an_altitude_is_added_changed_and_taken_away_touching_only_that_number() {
    let g = geo(FILE);
    // [10, 50] has none: it gets one. [11, 51, 100] has one: it changes.
    let with = set_altitude(FILE, &g.features[0], 0, 0, 0, Some(12.5)).unwrap();
    assert!(with.contains("[10, 50, 12.5]"), "{with}");
    assert_eq!(altitude(&with, &geo(&with).features[0], 0, 0, 0).unwrap(), Some(12.5));
    let changed = set_altitude(FILE, &g.features[0], 0, 0, 1, Some(250.0)).unwrap();
    assert!(changed.contains("[11, 51, 250]"), "{changed}");
    let e = je::minimal(FILE, &changed);
    assert!(e.end - e.start <= 3, "only the number: {e:?}");
    let gone = set_altitude(FILE, &g.features[0], 0, 0, 1, None).unwrap();
    assert!(gone.contains("[11, 51]") && !gone.contains("100"), "{gone}");
    assert_eq!(altitude(FILE, &g.features[0], 0, 0, 1).unwrap(), Some(100.0));
    assert_eq!(altitude(FILE, &g.features[0], 0, 0, 0).unwrap(), None);
    // The map still reads the two numbers it shows.
    assert_eq!(geo(&with).features[0].shapes[0], g.features[0].shapes[0]);
    // A polygon's first corner is written twice; both say the same.
    let square = set_altitude(FILE, &g.features[1], 0, 0, 0, Some(5.0)).unwrap();
    assert_eq!(square.matches("0, 0, 5").count(), 2, "{square}");
}

#[test]
fn comments_in_a_geojson_file_are_read_and_kept_through_every_kind_of_edit() {
    let g = geo(WITH_COMMENTS);
    assert_eq!(g.features.len(), 2, "read past the comments");
    let comments = |t: &str| t.matches("//").count() + t.matches("/*").count();
    assert_eq!(comments(WITH_COMMENTS), 7);
    let moved = move_vertex(WITH_COMMENTS, &g.features[0], 0, 0, 1, [11.5, 51.5], 6).unwrap();
    assert_eq!(comments(&moved), 7, "{moved}");
    let added = insert_vertex(&moved, &geo(&moved).features[0], 0, 0, 1, [11.7, 51.7], 6).unwrap();
    assert_eq!(comments(&added), 7, "{added}");
    let extended = extend_line(&added, &geo(&added).features[0], 0, false, [13.0, 49.0], 6).unwrap();
    assert_eq!(comments(&extended), 7, "{extended}");
    let high = set_altitude(&extended, &geo(&extended).features[0], 0, 0, 0, Some(40.0)).unwrap();
    assert_eq!(comments(&high), 7, "{high}");
    let h = geo(&high);
    assert_eq!(h.features[0].shapes[0], Shape::Line(vec![[10.0, 50.0], [11.5, 51.5], [11.7, 51.7], [12.0, 50.0], [13.0, 49.0]]));
    // Only small changes in the text: the first line and the tail are untouched.
    assert!(high.starts_with("// Walks near Berlin: edit freely.\n{"));
    assert!(high.ends_with("// a square\n  ]\n}\n"));
    let removed = delete_vertex(&high, &h.features[0], 0, 0, 3).unwrap();
    assert!(removed.contains("// start") && removed.contains("// a square"), "{removed}");
    let gone = delete_features(&removed, &[geo(&removed).features[1].span.bytes.start]).unwrap();
    assert!(gone.contains("// the usual") && gone.contains("/* the route */"), "{gone}");
    assert!(geojson::parse(&gone).problems.is_empty(), "{gone}");
}
