use super::*;

const COLLECTION: &str = r##"{
  "type": "FeatureCollection",
  "features": [
    { "type": "Feature", "properties": { "name": "Here", "marker-color": "#f00", "marker-size": "large", "pop": 12 },
      "geometry": { "type": "Point", "coordinates": [10.5, 20.25, 99] } },
    { "type": "Feature", "properties": { "stroke": "#00ff00", "stroke-width": 3, "stroke-opacity": 0.5 },
      "geometry": { "type": "LineString", "coordinates": [[0, 0], [1, 1], [2, 0]] } },
    { "type": "Feature", "properties": { "fill": "#0000ff", "fill-opacity": 0.25, "tags": ["a", "b"] },
      "geometry": { "type": "Polygon", "coordinates": [
        [[0, 0], [10, 0], [10, 10], [0, 10], [0, 0]],
        [[3, 3], [3, 6], [6, 6], [6, 3], [3, 3]] ] } },
    { "type": "Feature", "properties": null,
      "geometry": { "type": "MultiPolygon", "coordinates": [
        [[[20, 0], [22, 0], [22, 2], [20, 0]]], [[[30, 0], [32, 0], [32, 2], [30, 0]]] ] } },
    { "type": "Feature", "properties": {}, "geometry": { "type": "GeometryCollection", "geometries": [
        { "type": "MultiPoint", "coordinates": [[1, 1], [2, 2]] },
        { "type": "MultiLineString", "coordinates": [[[0, 0], [1, 0]], [[5, 5], [6, 6]]] } ] } },
    { "type": "Feature", "properties": {}, "geometry": null }
  ]
}"##;

#[test]
fn reads_every_geometry() {
    let geo = parse(COLLECTION);
    assert!(geo.problems.is_empty(), "{:?}", geo.problems);
    assert_eq!(geo.features.len(), 6);
    assert_eq!(geo.features[0].shapes, vec![Shape::Point([10.5, 20.25])]);
    assert_eq!(geo.features[1].shapes.len(), 1);
    let Shape::Polygon(rings) = &geo.features[2].shapes[0] else { panic!() };
    assert_eq!(rings.len(), 2);
    assert_eq!(geo.features[3].shapes.len(), 2);
    assert_eq!(geo.features[3].kind, "MultiPolygon");
    assert_eq!(geo.features[4].shapes.len(), 4);
    assert!(geo.features[5].shapes.is_empty() && geo.features[5].bbox.is_none());
    assert_eq!(geo.bbox, Some([0.0, 0.0, 32.0, 20.25]));
}

#[test]
fn keeps_properties_and_simplestyle() {
    let geo = parse(COLLECTION);
    let f = &geo.features[0];
    assert_eq!(f.label(), "Here");
    assert!(f.props.contains(&("pop".to_string(), "12".to_string())));
    assert_eq!(f.style.marker_color, Some([255, 0, 0]));
    assert_eq!(f.style.marker_size, Some(MarkerSize::Large));
    let l = &geo.features[1].style;
    assert_eq!((l.stroke, l.stroke_width, l.stroke_opacity), (Some([0, 255, 0]), Some(3.0), Some(0.5)));
    let p = &geo.features[2];
    assert_eq!((p.style.fill, p.style.fill_opacity), (Some([0, 0, 255]), Some(0.25)));
    assert!(p.props.contains(&("tags".to_string(), "[\"a\", \"b\"]".to_string())));
    assert_eq!(geo.features[3].label(), "MultiPolygon");
}

#[test]
fn features_know_their_place_in_the_text() {
    let geo = parse(COLLECTION);
    let f = &geo.features[0];
    assert_eq!(f.start, (3, 4));
    assert_eq!(f.end.0, 4);
    assert_eq!(geo.feature_at_line(3), Some(0));
    assert_eq!(geo.feature_at_line(4), Some(0));
    assert_eq!(geo.feature_at_line(5), Some(1));
    assert_eq!(geo.feature_at_line(0), None);
    assert_eq!(geo.feature_at(3, 4), Some(0));
    assert_eq!(geo.feature_at(3, 3), None);
    // Several features on one line are told apart by column.
    let one = parse(r#"{"type":"FeatureCollection","features":[{"type":"Point","coordinates":[1,2]},{"type":"Point","coordinates":[3,4]}]}"#);
    assert_eq!(one.feature_at(0, 50), Some(0));
    assert_eq!(one.feature_at(0, 90), Some(1));
    assert_eq!(one.feature_at(0, 5), None);
    // Characters, not bytes.
    let geo = parse("{\"type\":\"Feature\",\"properties\":{\"n\":\"\u{e9}\u{e9}\"},\"geometry\":{\"type\":\"Point\",\"coordinates\":[1,2]}}");
    assert_eq!(geo.features[0].end, (0, 90));
}

#[test]
fn bare_geometry_and_single_feature() {
    let geo = parse(r#"{"type":"Point","coordinates":[5,6]}"#);
    assert_eq!(geo.features.len(), 1);
    assert_eq!(geo.features[0].shapes, vec![Shape::Point([5.0, 6.0])]);
    let geo = parse(r#"{"type":"Feature","geometry":{"type":"LineString","coordinates":[[0,0],[1,1]]},"properties":{"name":"x"}}"#);
    assert_eq!(geo.features[0].label(), "x");
}

#[test]
fn bad_parts_are_reported_and_the_rest_is_kept() {
    let src = r#"{"type":"FeatureCollection","features":[
{"type":"Feature","geometry":{"type":"Point","coordinates":[1,2]}},
{"type":"Feature","geometry":{"type":"Point","coordinates":[1,95]}},
{"type":"Feature","geometry":{"type":"Point","coordinates":["x"]}},
{"type":"Feature","geometry":{"type":"Polygon","coordinates":[[[0,0],[1,1]]]}},
{"type":"Feature","geometry":{"type":"Circle","coordinates":[0,0]}},
{"type":"Banana"},
{"type":"Feature","geometry":{"type":"Point","coordinates":[3,4]}}
]}"#;
    let geo = parse(src);
    let shapes: Vec<_> = geo.features.iter().filter(|f| !f.shapes.is_empty()).collect();
    assert_eq!(shapes.len(), 2);
    let lines: Vec<usize> = geo.problems.iter().map(|p| p.line).collect();
    assert!(lines.contains(&2) && lines.contains(&3) && lines.contains(&4) && lines.contains(&5) && lines.contains(&6), "{lines:?}");
}

#[test]
fn broken_json_inside_the_list_costs_one_feature() {
    let src = "{\"type\":\"FeatureCollection\",\"features\":[\n{\"type\":\"Feature\",\"geometry\":{\"type\":\"Point\",\"coordinates\":[1,2]}},\n{\"type\":\"Feature\",\"geometry\":{\"type\":\"Point\",\"coordinates\":[1,@]}},\n{\"type\":\"Feature\",\"geometry\":{\"type\":\"Point\",\"coordinates\":[3,4]}}\n]}";
    let geo = parse(src);
    assert_eq!(geo.features.iter().filter(|f| !f.shapes.is_empty()).count(), 2, "{:?}", geo.problems);
    assert!(!geo.problems.is_empty() && geo.problems.iter().all(|p| p.line == 2), "{:?}", geo.problems);
}

#[test]
fn not_json_is_one_problem() {
    for text in ["", "{", "[1,2", "{\"type\": }", "hello", "[1,2,3]", "{\"features\":[]}"] {
        let geo = parse(text);
        assert!(geo.features.is_empty());
        assert_eq!(geo.problems.len(), 1, "{text:?}: {:?}", geo.problems);
    }
}

#[test]
fn rings_are_closed_and_holes_kept() {
    let geo = parse(r#"{"type":"Polygon","coordinates":[[[0,0],[4,0],[4,4],[0,4]]]}"#);
    let Shape::Polygon(rings) = &geo.features[0].shapes[0] else { panic!() };
    assert_eq!(rings[0].len(), 5);
    assert_eq!(rings[0][0], rings[0][4]);
}

#[test]
fn deep_nesting_does_not_overflow() {
    let text = format!("{}1{}", "[".repeat(5000), "]".repeat(5000));
    let geo = parse(&text);
    assert!(geo.features.is_empty());
    assert!(!geo.problems.is_empty());
}

#[test]
fn detection() {
    assert!(crate::json_edit::is_geojson(r#"{"type":"FeatureCollection","features":[]}"#));
    assert!(crate::json_edit::is_geojson("{\n  \"name\": \"x\",\n  \"type\" : \"Feature\", \"geometry\": null}"));
    assert!(crate::json_edit::is_geojson(r#"{"type":"MultiPolygon","coordinates":[]}"#));
    assert!(crate::json_edit::is_geojson(r#"{"crs":{"type":"name"},"type":"FeatureCollection"}"#));
    assert!(!crate::json_edit::is_geojson(r#"{"name":"x","items":[{"type":"Feature"}]}"#));
    assert!(!crate::json_edit::is_geojson(r#"{"type":"person","kind":"Feature"}"#));
    assert!(!crate::json_edit::is_geojson("[1,2,3]"));
    assert!(!crate::json_edit::is_geojson(""));
    assert!(!crate::json_edit::is_geojson(r#"{"type": 5}"#));
}

#[test]
fn simplestyle_edge_cases() {
    let geo = parse(r##"{"type":"Feature","properties":{"marker-color":"abc","stroke":"nope","stroke-width":-1,"fill":"#12345678","marker-size":"huge"},"geometry":null}"##);
    let s = &geo.features[0].style;
    assert_eq!(s.marker_color, Some([0xaa, 0xbb, 0xcc]));
    assert_eq!((s.stroke, s.stroke_width, s.fill, s.marker_size), (None, None, None, None));
}

#[test]
fn spans_cover_the_feature_its_geometry_and_each_shape() {
    let src = COLLECTION;
    let geo = parse(src);
    let f = &geo.features[0];
    assert!(src[f.span.bytes.clone()].starts_with("{ \"type\": \"Feature\"") && src[f.span.bytes.clone()].ends_with('}'));
    let g = f.geometry_span.as_ref().unwrap();
    assert!(src[g.bytes.clone()].starts_with("{ \"type\": \"Point\"") && src[g.bytes.clone()].ends_with('}'));
    assert_eq!(f.shape_spans.len(), f.shapes.len());
    assert_eq!(&src[f.shape_spans[0].bytes.clone()], "[10.5, 20.25, 99]");
    assert_eq!((f.span.start, f.span.end), (f.start, f.end));
    // A multi-geometry has a span for each part; a collection's parts come from several geometries.
    let m = &geo.features[3];
    assert_eq!(m.shape_spans.len(), 2);
    assert_eq!(&src[m.shape_spans[1].bytes.clone()], "[[[30, 0], [32, 0], [32, 2], [30, 0]]]");
    let c = &geo.features[4];
    assert_eq!(c.shape_spans.len(), c.shapes.len());
    assert_eq!(&src[c.shape_spans[3].bytes.clone()], "[[5, 5], [6, 6]]");
    assert!(geo.features[5].geometry_span.is_none() && geo.features[5].shape_spans.is_empty());
    assert_eq!(geo.features.iter().map(|f| f.shape_spans.len()).sum::<usize>(), geo.features.iter().map(|f| f.shapes.len()).sum::<usize>());
}

#[test]
fn comments_are_read_past_and_the_spans_still_line_up() {
    let text = "// a header comment\n{\n  \"type\": \"FeatureCollection\", // note\n  \"features\": [\n    /* first */ {\"type\": \"Feature\", \"properties\": {\"name\": \"A\"}, \"geometry\": {\"type\": \"Point\", \"coordinates\": [1, 2]}}, // trailing\n    {\"type\": \"Feature\", \"properties\": {}, \"geometry\": {\"type\": \"LineString\", \"coordinates\": [[0, 0], // here\n      [1, 1]]}},\n  ]\n}\n// the end\n";
    let geo = parse(text);
    assert!(geo.problems.is_empty(), "{:?}", geo.problems);
    assert_eq!(geo.features.len(), 2);
    assert_eq!(geo.features[0].shapes, [Shape::Point([1.0, 2.0])]);
    assert_eq!(geo.features[1].shapes, [Shape::Line(vec![[0.0, 0.0], [1.0, 1.0]])]);
    // A feature's span is its own braces, comments left out of it.
    let f = &geo.features[0];
    assert!(text[f.span.bytes.clone()].starts_with("{\"type\": \"Feature\"") && text[f.span.bytes.clone()].ends_with("}}"));
    assert_eq!(geo.features[1].start.0, 5, "line numbers count the comment lines");
    // A bad feature next to a comment still costs only itself.
    let broken = "{\"type\":\"FeatureCollection\",\"features\":[ // x\n {\"type\":\"Feature\",\"geometry\":{\"type\":\"Point\",\"coordinates\":[5,]}}, /* y, */ {\"type\":\"Feature\",\"geometry\":{\"type\":\"Point\",\"coordinates\":[1,2]}}]}";
    assert_eq!(parse(broken).features.iter().filter(|f| !f.shapes.is_empty()).count(), 1);
}
