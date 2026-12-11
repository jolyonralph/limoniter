use super::*;
use serde_json::json;

fn pt(x: f64, y: f64) -> P {
    P::new(x, y)
}

fn sample() -> Vec<Feat> {
    let mut a = Feat::new(G::Point(P::xyz(13.405, 52.52, Some(34.0)))).with("name", "Berlin").with("pop", 3_700_000).with("capital", true);
    a.props.insert("marker-color".into(), "#ff0000".into());
    let mut b = Feat::new(G::Line(vec![pt(0.0, 0.0), pt(1.5, 2.5), pt(3.0, 1.0)])).with("name", "Route").with("length", 12.5);
    b.props.insert("stroke".into(), "#00ff80".into());
    b.props.insert("stroke-width".into(), json!(3));
    b.props.insert("stroke-opacity".into(), json!(0.5));
    let mut c = Feat::new(G::Polygon(vec![vec![pt(0.0, 0.0), pt(10.0, 0.0), pt(10.0, 10.0), pt(0.0, 10.0), pt(0.0, 0.0)], vec![pt(2.0, 2.0), pt(2.0, 4.0), pt(4.0, 4.0), pt(4.0, 2.0), pt(2.0, 2.0)]])).with("name", "Park");
    c.props.insert("fill".into(), "#336699".into());
    c.props.insert("fill-opacity".into(), json!(0.4));
    let d = Feat::new(G::MultiPoint(vec![pt(1.0, 1.0), pt(2.0, 2.0)])).with("name", "Pair");
    let e = Feat::new(G::MultiLine(vec![vec![pt(0.0, 0.0), pt(1.0, 1.0)], vec![pt(5.0, 5.0), pt(6.0, 7.0)]])).with("name", "Split");
    let f = Feat::new(G::MultiPolygon(vec![vec![vec![pt(20.0, 20.0), pt(21.0, 20.0), pt(21.0, 21.0), pt(20.0, 20.0)]], vec![vec![pt(30.0, 30.0), pt(31.0, 30.0), pt(31.0, 31.0), pt(30.0, 30.0)]]])).with("name", "Islands");
    vec![a, b, c, d, e, f]
}

fn geoms(feats: &[Feat]) -> Vec<Option<G>> {
    feats.iter().map(|f| f.geom.clone()).collect()
}

fn names(feats: &[Feat]) -> Vec<String> {
    feats.iter().map(|f| f.name().unwrap_or_default()).collect()
}

fn back(format: Format, bytes: &[u8]) -> Imported {
    import_one(format, &format!("x.{}", format.ext()), bytes, &Options::default()).unwrap_or_else(|e| panic!("{format:?}: {e}"))
}

#[test]
fn geojson_round_trips_through_text_and_jsonl() {
    let feats = sample();
    let text = collection_text(&feats);
    assert_eq!(read_geojson(&text).unwrap(), feats);
    let lines = export(Format::GeoJsonL, &feats, "x").unwrap();
    assert_eq!(String::from_utf8(lines.bytes.clone()).unwrap().lines().count(), feats.len());
    assert_eq!(back(Format::GeoJsonL, &lines.bytes).feats, feats);
}

#[test]
fn kml_round_trip_keeps_geometry_properties_and_colours() {
    let feats = sample();
    let kml = export(Format::Kml, &feats, "sample").unwrap();
    let got = back(Format::Kml, &kml.bytes).feats;
    assert_eq!(geoms(&got), geoms(&feats));
    assert_eq!(names(&got), names(&feats));
    assert_eq!(got[0].props["pop"], json!(3_700_000));
    assert_eq!(got[0].props["marker-color"], "#ff0000");
    assert_eq!(got[1].props["stroke"], "#00ff80");
    assert_eq!(got[1].props["stroke-width"], json!(3.0));
    assert_eq!(got[1].props["stroke-opacity"], json!(0.5));
    assert_eq!(got[2].props["fill"], "#336699");
    assert_eq!(got[2].props["fill-opacity"], json!(0.4));
    let kmz = export(Format::Kmz, &feats, "sample").unwrap();
    assert_eq!(geoms(&back(Format::Kmz, &kmz.bytes).feats), geoms(&feats));
}

const EARTH_KML: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<kml xmlns="http://www.opengis.net/kml/2.2" xmlns:gx="http://www.google.com/kml/ext/2.2">
<Document>
  <name>Trip.kml</name>
  <Style id="line-a"><LineStyle><color>ff0000ff</color><width>4</width></LineStyle></Style>
  <Style id="poly-a"><LineStyle><color>ff00ff00</color></LineStyle><PolyStyle><color>7f00ffff</color></PolyStyle></Style>
  <StyleMap id="pin"><Pair><key>normal</key><styleUrl>#line-a</styleUrl></Pair><Pair><key>highlight</key><styleUrl>#poly-a</styleUrl></Pair></StyleMap>
  <Folder>
    <name>Stops</name>
    <Placemark><name>Dock &amp; Pier</name><description><![CDATA[<b>Nice</b> view]]></description>
      <styleUrl>#pin</styleUrl>
      <ExtendedData><Data name="rating"><value>5</value></Data></ExtendedData>
      <Point><coordinates>-122.42,37.8,10</coordinates></Point></Placemark>
    <Folder><name>Walks</name>
      <Placemark><name>Path</name><styleUrl>#line-a</styleUrl>
        <LineString><tessellate>1</tessellate><coordinates>
          -122.4,37.8,0 -122.5,37.9,0
        </coordinates></LineString></Placemark>
    </Folder>
  </Folder>
  <Placemark><name>Zone</name><styleUrl>#poly-a</styleUrl>
    <Polygon><outerBoundaryIs><LinearRing><coordinates>0,0 4,0 4,4 0,4 0,0</coordinates></LinearRing></outerBoundaryIs>
      <innerBoundaryIs><LinearRing><coordinates>1,1 1,2 2,2 2,1 1,1</coordinates></LinearRing></innerBoundaryIs></Polygon></Placemark>
  <Placemark><name>Both</name><MultiGeometry><Point><coordinates>1,2</coordinates></Point><LineString><coordinates>1,2 3,4</coordinates></LineString></MultiGeometry></Placemark>
  <Placemark><name>Recorded</name><gx:Track><when>2024-01-01T10:00:00Z</when><when>2024-01-01T10:01:00Z</when><gx:coord>8.5 47.1 400</gx:coord><gx:coord>8.6 47.2 410</gx:coord></gx:Track></Placemark>
  <NetworkLink><name>Live</name></NetworkLink>
</Document></kml>"##;

#[test]
fn a_google_earth_kml_with_styles_and_folders_reads() {
    let got = back(Format::Kml, EARTH_KML.as_bytes());
    let f = &got.feats;
    assert_eq!(f.len(), 5);
    assert_eq!(f[0].props["name"], "Dock & Pier");
    assert_eq!(f[0].props["description"], "<b>Nice</b> view", "HTML in a description is kept as written");
    assert_eq!(f[0].props["folder"], "Stops");
    assert_eq!(f[0].props["rating"], json!(5));
    assert_eq!(f[0].geom, Some(G::Point(P::xyz(-122.42, 37.8, Some(10.0)))));
    assert!(f[0].props.get("stroke").is_none(), "a point doesn't take a line's colour");
    assert_eq!(f[1].props["folder"], "Stops/Walks");
    assert_eq!(f[1].props["stroke"], "#ff0000");
    assert_eq!(f[1].props["stroke-width"], json!(4.0));
    assert_eq!(f[2].props["fill"], "#ffff00");
    assert_eq!(f[2].props["fill-opacity"], json!(0.5));
    assert_eq!(f[2].props["stroke"], "#00ff00");
    assert!(matches!(&f[2].geom, Some(G::Polygon(r)) if r.len() == 2));
    assert!(matches!(&f[3].geom, Some(G::Collection(c)) if c.len() == 2));
    assert_eq!(f[4].props["coordinateProperties"]["times"][1], "2024-01-01T10:01:00Z");
    assert!(got.notes.iter().any(|n| n.contains('1')), "the network link is mentioned");
    // And it goes back out and in again with folders and tracks kept.
    let out = export(Format::Kml, f, "t").unwrap();
    let again = back(Format::Kml, &out.bytes).feats;
    assert_eq!(geoms(&again), geoms(f));
    assert_eq!(again[1].props["folder"], "Stops/Walks");
    assert_eq!(again[4].props["coordinateProperties"], f[4].props["coordinateProperties"]);
}

const GARMIN_GPX: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<gpx creator="Garmin Connect" version="1.1" xmlns="http://www.topografix.com/GPX/1/1"
 xmlns:gpxtpx="http://www.garmin.com/xmlschemas/TrackPointExtension/v1" xmlns:gpxx="http://www.garmin.com/xmlschemas/GpxExtensions/v3">
 <metadata><name>Morning run</name><time>2024-05-01T06:00:00Z</time></metadata>
 <wpt lat="47.37" lon="8.54"><ele>408.2</ele><name>Start</name><sym>Flag, Green</sym></wpt>
 <rte><name>Plan</name><rtept lat="47.0" lon="8.0"/><rtept lat="47.1" lon="8.1"/></rte>
 <trk><name>Run</name><type>running</type>
  <extensions><gpxx:TrackExtension><gpxx:DisplayColor>Red</gpxx:DisplayColor></gpxx:TrackExtension></extensions>
  <trkseg>
   <trkpt lat="47.370" lon="8.540"><ele>408.0</ele><time>2024-05-01T06:00:00Z</time><extensions><gpxtpx:TrackPointExtension><gpxtpx:atemp>14.0</gpxtpx:atemp><gpxtpx:hr>120</gpxtpx:hr><gpxtpx:cad>80</gpxtpx:cad></gpxtpx:TrackPointExtension></extensions></trkpt>
   <trkpt lat="47.371" lon="8.541"><ele>409.5</ele><time>2024-05-01T06:00:05Z</time><extensions><gpxtpx:TrackPointExtension><gpxtpx:hr>124</gpxtpx:hr></gpxtpx:TrackPointExtension></extensions></trkpt>
  </trkseg>
  <trkseg><trkpt lat="47.38" lon="8.55"><time>2024-05-01T06:10:00Z</time></trkpt></trkseg>
 </trk>
</gpx>"##;

#[test]
fn a_garmin_gpx_reads_with_extensions_and_round_trips() {
    let got = back(Format::Gpx, GARMIN_GPX.as_bytes()).feats;
    assert_eq!(got.len(), 3);
    assert_eq!(got[0].geom, Some(G::Point(P::xyz(8.54, 47.37, Some(408.2)))));
    assert_eq!(got[0].props["name"], "Start");
    assert!(matches!(&got[1].geom, Some(G::Line(l)) if l.len() == 2));
    let track = &got[2];
    assert!(matches!(&track.geom, Some(G::MultiLine(l)) if l.len() == 2 && l[0].len() == 2));
    assert_eq!(track.props["stroke"], "#ff0000");
    let cp = &track.props["coordinateProperties"];
    assert_eq!(cp["times"][0][1], "2024-05-01T06:00:05Z");
    assert_eq!(cp["heart"][0][0], json!(120));
    assert_eq!(cp["heart"][0][1], json!(124));
    assert_eq!(cp["cadence"][0][0], json!(80));
    let out = export(Format::Gpx, &got, "run").unwrap();
    let again = back(Format::Gpx, &out.bytes).feats;
    assert_eq!(geoms(&again), geoms(&got));
    assert_eq!(again[2].props["coordinateProperties"], track.props["coordinateProperties"]);
    assert_eq!(again[2].props["stroke"], "#ff0000");
    assert_eq!(again[0].props["sym"], "Flag, Green");
}

#[test]
fn gpx_export_says_polygons_become_tracks() {
    let out = export(Format::Gpx, &sample(), "s").unwrap();
    assert!(!out.notes.is_empty());
    let got = back(Format::Gpx, &out.bytes).feats;
    assert!(got.iter().any(|f| f.name().as_deref() == Some("Berlin")));
}

#[test]
fn tcx_activities_and_courses_read() {
    let tcx = r##"<?xml version="1.0"?>
<TrainingCenterDatabase xmlns="http://www.garmin.com/xmlschemas/TrainingCenterDatabase/v2">
<Activities><Activity Sport="Biking"><Id>2024-05-01T06:00:00Z</Id>
 <Lap StartTime="2024-05-01T06:00:00Z"><TotalTimeSeconds>60</TotalTimeSeconds><DistanceMeters>500.5</DistanceMeters>
  <Track>
   <Trackpoint><Time>2024-05-01T06:00:00Z</Time><Position><LatitudeDegrees>47.1</LatitudeDegrees><LongitudeDegrees>8.1</LongitudeDegrees></Position><AltitudeMeters>400</AltitudeMeters><HeartRateBpm><Value>100</Value></HeartRateBpm></Trackpoint>
   <Trackpoint><Time>2024-05-01T06:00:10Z</Time></Trackpoint>
   <Trackpoint><Time>2024-05-01T06:00:20Z</Time><Position><LatitudeDegrees>47.2</LatitudeDegrees><LongitudeDegrees>8.2</LongitudeDegrees></Position><HeartRateBpm><Value>110</Value></HeartRateBpm></Trackpoint>
  </Track></Lap></Activity></Activities>
<Courses><Course><Name>Loop</Name><Track><Trackpoint><Position><LatitudeDegrees>1</LatitudeDegrees><LongitudeDegrees>2</LongitudeDegrees></Position></Trackpoint><Trackpoint><Position><LatitudeDegrees>1.5</LatitudeDegrees><LongitudeDegrees>2.5</LongitudeDegrees></Position></Trackpoint></Track>
 <CoursePoint><Name>Turn</Name><PointType>Left</PointType><Position><LatitudeDegrees>1.5</LatitudeDegrees><LongitudeDegrees>2.5</LongitudeDegrees></Position></CoursePoint></Course></Courses>
</TrainingCenterDatabase>"##;
    let got = back(Format::Tcx, tcx.as_bytes()).feats;
    assert_eq!(got.len(), 3);
    assert_eq!(got[0].geom, Some(G::Line(vec![P::xyz(8.1, 47.1, Some(400.0)), pt(8.2, 47.2)])));
    assert_eq!(got[0].props["sport"], "Biking");
    assert_eq!(got[0].props["distance_meters"], json!(500.5));
    assert_eq!(got[0].props["coordinateProperties"]["heart"], json!([100, 110]));
    assert_eq!(got[1].props["name"], "Loop");
    assert_eq!(got[2].props["type"], "Left");
}

#[test]
fn osm_nodes_ways_and_areas() {
    let osm = r##"<?xml version="1.0"?><osm version="0.6">
<node id="1" lat="50.0" lon="8.0"/><node id="2" lat="50.0" lon="8.1"/><node id="3" lat="50.1" lon="8.1"/><node id="4" lat="50.1" lon="8.0"/>
<node id="5" lat="50.05" lon="8.05"><tag k="amenity" v="cafe"/><tag k="name" v="Ritter"/><tag k="seats" v="12"/></node>
<way id="10"><nd ref="1"/><nd ref="2"/><nd ref="3"/><tag k="highway" v="residential"/></way>
<way id="11"><nd ref="1"/><nd ref="2"/><nd ref="3"/><nd ref="4"/><nd ref="1"/><tag k="building" v="yes"/></way>
<way id="12"><nd ref="1"/><nd ref="2"/><nd ref="3"/><nd ref="4"/><nd ref="1"/><tag k="highway" v="service"/></way>
<relation id="20"><member type="way" ref="11" role="outer"/></relation>
</osm>"##;
    let got = back(Format::Osm, osm.as_bytes());
    assert_eq!(got.feats.len(), 4);
    assert_eq!(got.feats[0].props["seats"], json!(12));
    assert_eq!(got.feats[0].id, Some(json!("node/5")));
    assert!(matches!(got.feats[1].geom, Some(G::Line(_))));
    assert!(matches!(got.feats[2].geom, Some(G::Polygon(_))));
    assert!(matches!(got.feats[3].geom, Some(G::Line(_))), "a closed road is still a line");
    assert_eq!(got.notes.len(), 1, "the relation is mentioned");
}

#[test]
fn csv_finds_columns_keeps_numbers_and_reads_wkt() {
    let csv = "id,name,Latitude,Longitude,height,zip\n1,\"Smith, J\",52.5,13.4,34.5,01234\n2,Plain,48.1,11.6,,80331\n3,Bad,,,,\n";
    let got = back(Format::Csv, csv.as_bytes());
    assert_eq!(got.feats.len(), 2);
    assert_eq!(got.feats[0].geom, Some(G::Point(pt(13.4, 52.5))));
    assert_eq!(got.feats[0].props["name"], "Smith, J");
    assert_eq!(got.feats[0].props["id"], json!(1));
    assert_eq!(got.feats[0].props["height"], json!(34.5));
    assert_eq!(got.feats[0].props["zip"], "01234", "a code with a leading zero stays text");
    assert!(got.feats[1].props.get("height").is_none());
    let tsv = "x\ty\tlabel\n8.5\t47.1\ta\n";
    assert_eq!(back(Format::Csv, tsv.as_bytes()).feats[0].geom, Some(G::Point(pt(8.5, 47.1))));
    let semicolon = "lat;lon;n\n1,5;2,5;x\n";
    assert_eq!(back(Format::Csv, semicolon.as_bytes()).feats[0].geom, Some(G::Point(pt(2.5, 1.5))));
    let wkt = "name,wkt\nA,\"POINT (1 2)\"\nB,\"LINESTRING (0 0, 1 1)\"\n";
    let got = back(Format::Csv, wkt.as_bytes());
    assert_eq!(got.feats[1].geom, Some(G::Line(vec![pt(0.0, 0.0), pt(1.0, 1.0)])));
    assert!(import_one(Format::Csv, "a.csv", b"a,b\n1,2\n", &Options::default()).is_err());
    // Chosen columns.
    let odd = "p,q\n5,6\n";
    let chosen = Options { columns: Columns { lat: Some(0), lon: Some(1) }, ..Default::default() };
    assert_eq!(import_one(Format::Csv, "a.csv", odd.as_bytes(), &chosen).unwrap().feats[0].geom, Some(G::Point(pt(6.0, 5.0))));
}

#[test]
fn csv_round_trips_points_and_other_geometries() {
    let points: Vec<Feat> = sample().into_iter().take(1).collect();
    let out = export(Format::Csv, &points, "p").unwrap();
    let text = String::from_utf8(out.bytes.clone()).unwrap();
    assert!(text.starts_with("lon,lat,alt,name,pop,capital,marker-color"), "{text}");
    let got = back(Format::Csv, &out.bytes).feats;
    assert_eq!(got[0].geom, points[0].geom);
    assert_eq!(got[0].props["pop"], json!(3_700_000));
    let all = sample();
    let out = export(Format::Csv, &all, "all").unwrap();
    let got = back(Format::Csv, &out.bytes).feats;
    assert_eq!(geoms(&got), geoms(&all));
    assert_eq!(names(&got), names(&all));
}

#[test]
fn wkt_and_wkb_read_and_write() {
    let all = sample();
    let out = export(Format::Wkt, &all, "w").unwrap();
    let got = back(Format::Wkt, &out.bytes).feats;
    assert_eq!(geoms(&got), geoms(&all));
    assert_eq!(crate::geo_wkt::parse_one("SRID=4326;POINT(1 2)"), Some(G::Point(pt(1.0, 2.0))));
    assert_eq!(crate::geo_wkt::parse_one("POINT Z (1 2 3)"), Some(G::Point(P::xyz(1.0, 2.0, Some(3.0)))));
    assert_eq!(crate::geo_wkt::parse_one("POINT M (1 2 3)"), Some(G::Point(pt(1.0, 2.0))));
    assert_eq!(crate::geo_wkt::parse_one("POINTZM(1 2 3 4)"), Some(G::Point(P::xyz(1.0, 2.0, Some(3.0)))));
    assert_eq!(crate::geo_wkt::parse_one("POINT EMPTY"), None);
    assert!(matches!(crate::geo_wkt::parse_one("GEOMETRYCOLLECTION (POINT (1 2), LINESTRING (0 0, 1 1))"), Some(G::Collection(c)) if c.len() == 2));
    assert_eq!(crate::geo_wkt::parse_one("MULTIPOINT ((1 2), (3 4))"), Some(G::MultiPoint(vec![pt(1.0, 2.0), pt(3.0, 4.0)])));
    assert_eq!(crate::geo_wkt::parse_one("MULTIPOINT (1 2, 3 4)"), Some(G::MultiPoint(vec![pt(1.0, 2.0), pt(3.0, 4.0)])));
    // Little-endian WKB of POINT(1 2), and big-endian, and EWKB with SRID.
    assert_eq!(crate::geo_wkt::parse_one("0101000000000000000000F03F0000000000000040"), Some(G::Point(pt(1.0, 2.0))));
    assert_eq!(crate::geo_wkt::parse_one("00000000013FF00000000000004000000000000000"), Some(G::Point(pt(1.0, 2.0))));
    assert_eq!(crate::geo_wkt::parse_one("0101000020E6100000000000000000F03F0000000000000040"), Some(G::Point(pt(1.0, 2.0))));
    // A line, little-endian.
    assert_eq!(crate::geo_wkt::parse_one("010200000002000000000000000000F03F000000000000004000000000000008400000000000001040"), Some(G::Line(vec![pt(1.0, 2.0), pt(3.0, 4.0)])));
    // Several, one to a line, and trouble reported.
    assert_eq!(back(Format::Wkt, b"POINT (1 2)\nPOINT (3 4)\n").feats.len(), 2);
    assert!(import_one(Format::Wkt, "a.wkt", b"NOPE (1 2)", &Options::default()).is_err());
}

#[test]
fn polylines_decode_the_known_example_and_round_trip() {
    let l = polyline_decode("_p~iF~ps|U_ulLnnqC_mqNvxq`@", 5).unwrap();
    assert_eq!(l, vec![pt(-120.2, 38.5), pt(-120.95, 40.7), pt(-126.453, 43.252)]);
    assert_eq!(polyline_encode(&l, 5), "_p~iF~ps|U_ulLnnqC_mqNvxq`@");
    let got = back(Format::Polyline, b"_p~iF~ps|U_ulLnnqC_mqNvxq`@\n");
    assert_eq!(got.feats[0].geom, Some(G::Line(l.clone())));
    // Precision 6 is worked out from the range.
    let six = polyline_encode(&[pt(-120.234567, 38.5), pt(-179.5, 89.5)], 6);
    let got = back(Format::Polyline, six.as_bytes());
    assert_eq!(got.feats[0].geom, Some(G::Line(vec![pt(-120.234567, 38.5), pt(-179.5, 89.5)])));
    // Export: lines only.
    let out = export(Format::Polyline, &sample(), "p").unwrap();
    assert_eq!(String::from_utf8(out.bytes.clone()).unwrap().lines().count(), 3, "a line and the two parts of a multiline");
    assert!(!out.notes.is_empty());
}

const SPEC_TOPO: &str = r##"{
  "type": "Topology",
  "transform": {"scale": [0.5, 0.25], "translate": [100, 10]},
  "objects": {
    "places": {"type": "GeometryCollection", "geometries": [
      {"type": "Point", "coordinates": [2, 4], "properties": {"name": "P"}, "id": "p1"},
      {"type": "LineString", "arcs": [0, 1], "properties": {"name": "L"}},
      {"type": "Polygon", "arcs": [[2], [-4]], "properties": {"name": "Pg"}}
    ]},
    "other": {"type": "MultiLineString", "arcs": [[-1], [1]]}
  },
  "arcs": [
    [[0, 0], [2, 2]],
    [[2, 2], [2, 0]],
    [[0, 0], [8, 0], [0, 8], [-8, 0], [0, -8]],
    [[2, 2], [0, 2], [2, 0], [0, -2], [-2, 0]]
  ]
}"##;

#[test]
fn topojson_applies_transform_deltas_and_reversed_arcs() {
    let got = back(Format::TopoJson, SPEC_TOPO.as_bytes());
    let f = &got.feats;
    assert_eq!(f.len(), 4);
    assert_eq!(f[0].geom, Some(G::Point(pt(101.0, 11.0))));
    assert_eq!(f[0].id, Some(json!("p1")));
    // Arc 0: (0,0),(2,2) -> (100,10),(101,10.5); arc 1: (2,2),(4,2) -> (101,10.5),(102,10.5). Joined without a repeat.
    assert_eq!(f[1].geom, Some(G::Line(vec![pt(100.0, 10.0), pt(101.0, 10.5), pt(102.0, 10.5)])));
    let Some(G::Polygon(rings)) = &f[2].geom else { panic!("{:?}", f[2]) };
    assert_eq!(rings.len(), 2);
    assert_eq!(rings[0].first(), Some(&pt(100.0, 10.0)));
    // The hole is arc 3 backwards: (2,2),(2,4),(4,4),(4,2),(2,2) in steps of 0.5 and 0.25.
    assert_eq!(rings[1], vec![pt(101.0, 10.5), pt(102.0, 10.5), pt(102.0, 11.0), pt(101.0, 11.0), pt(101.0, 10.5)]);
    // The second object: a reversed arc 0, then arc 1; every object is read and the layer named.
    assert_eq!(f[3].props["topojson_object"], "other");
    assert_eq!(f[3].geom, Some(G::MultiLine(vec![vec![pt(101.0, 10.5), pt(100.0, 10.0)], vec![pt(101.0, 10.5), pt(102.0, 10.5)]])));
    assert_eq!(f[1].props["topojson_object"], "places");
}

#[test]
fn topojson_round_trips() {
    let feats = sample();
    let out = export(Format::TopoJson, &feats, "t").unwrap();
    let got = back(Format::TopoJson, &out.bytes).feats;
    assert_eq!(geoms(&got), geoms(&feats));
    assert_eq!(names(&got), names(&feats));
    assert_eq!(got[0].props["pop"], json!(3_700_000));
}

// ---- Shapefile fixture: written by hand, not by the writer.

fn le_f(v: f64) -> Vec<u8> {
    v.to_le_bytes().to_vec()
}

fn shp_file(kind: i32, records: &[Vec<u8>]) -> Vec<u8> {
    let mut body = Vec::new();
    for (i, r) in records.iter().enumerate() {
        body.extend(((i + 1) as u32).to_be_bytes());
        body.extend(((r.len() / 2) as u32).to_be_bytes());
        body.extend(r);
    }
    let mut h = vec![0u8; 100];
    h[0..4].copy_from_slice(&[0, 0, 0x27, 0x0A]);
    h[24..28].copy_from_slice(&(((100 + body.len()) / 2) as u32).to_be_bytes());
    h[28..32].copy_from_slice(&1000i32.to_le_bytes());
    h[32..36].copy_from_slice(&kind.to_le_bytes());
    h.extend(body);
    h
}

fn poly_record(kind: i32, rings: &[&[(f64, f64)]], z: Option<f64>) -> Vec<u8> {
    let mut r = kind.to_le_bytes().to_vec();
    for _ in 0..4 {
        r.extend(le_f(0.0));
    }
    let n: usize = rings.iter().map(|x| x.len()).sum();
    r.extend((rings.len() as i32).to_le_bytes());
    r.extend((n as i32).to_le_bytes());
    let mut at = 0;
    for x in rings {
        r.extend((at as i32).to_le_bytes());
        at += x.len();
    }
    for x in rings {
        for (px, py) in *x {
            r.extend(le_f(*px));
            r.extend(le_f(*py));
        }
    }
    if let Some(z) = z {
        r.extend(le_f(z));
        r.extend(le_f(z));
        for _ in 0..n {
            r.extend(le_f(z));
        }
    }
    r
}

fn dbf_file(names: &[(&str, u8, u8, u8)], rows: &[Vec<&str>]) -> Vec<u8> {
    let rec: usize = 1 + names.iter().map(|n| n.2 as usize).sum::<usize>();
    let head = 32 + 32 * names.len() + 1;
    let mut out = vec![3, 124, 1, 1];
    out.extend((rows.len() as u32).to_le_bytes());
    out.extend((head as u16).to_le_bytes());
    out.extend((rec as u16).to_le_bytes());
    out.resize(32, 0);
    for (n, k, len, dec) in names {
        let mut d = [0u8; 32];
        d[..n.len()].copy_from_slice(n.as_bytes());
        d[11] = *k;
        d[16] = *len;
        d[17] = *dec;
        out.extend(d);
    }
    out.push(0x0D);
    for r in rows {
        out.push(b' ');
        for (i, v) in r.iter().enumerate() {
            let len = names[i].2 as usize;
            let cell = if names[i].1 == b'N' || names[i].1 == b'F' { format!("{v:>len$}") } else { format!("{v:<len$}") };
            out.extend(cell.as_bytes());
        }
    }
    out.push(0x1A);
    out
}

fn area_sign(r: &[P]) -> f64 {
    r.windows(2).map(|w| w[0].x * w[1].y - w[1].x * w[0].y).sum()
}

#[test]
fn a_shapefile_with_holes_reads_with_its_attributes_and_prj() {
    let outer: &[(f64, f64)] = &[(0.0, 0.0), (0.0, 10.0), (10.0, 10.0), (10.0, 0.0), (0.0, 0.0)]; // clockwise
    let hole: &[(f64, f64)] = &[(2.0, 2.0), (4.0, 2.0), (4.0, 4.0), (2.0, 4.0), (2.0, 2.0)]; // counterclockwise
    let second: &[(f64, f64)] = &[(20.0, 20.0), (20.0, 22.0), (22.0, 22.0), (22.0, 20.0), (20.0, 20.0)];
    let shp = shp_file(5, &[poly_record(5, &[outer, hole], None), poly_record(5, &[second], None), 0i32.to_le_bytes().to_vec()]);
    let dbf = dbf_file(&[("NAME", b'C', 8, 0), ("POP", b'N', 6, 0), ("AREA", b'F', 10, 2), ("OK", b'L', 1, 0), ("DAY", b'D', 8, 0)], &[vec!["Lake", "12", "99.50", "T", "20240131"], vec!["Pond", "3", "1.25", "F", "20230102"], vec!["Nada", "", "", "?", ""]]);
    let prj = "GEOGCS[\"GCS_WGS_1984\",DATUM[\"D_WGS_1984\",SPHEROID[\"WGS_1984\",6378137.0,298.257223563]],PRIMEM[\"Greenwich\",0.0],UNIT[\"Degree\",0.0174532925199433]]";
    let files = vec![("lakes.shp".to_string(), shp), ("lakes.dbf".to_string(), dbf), ("lakes.PRJ".to_string(), prj.as_bytes().to_vec())];
    let got = import_files(files.clone(), &Options::default()).unwrap();
    assert_eq!(got.feats.len(), 3);
    let Some(G::Polygon(rings)) = &got.feats[0].geom else { panic!("{:?}", got.feats[0]) };
    assert_eq!(rings.len(), 2, "the hole is inside the outer ring");
    assert!(area_sign(&rings[0]) > 0.0 && area_sign(&rings[1]) < 0.0, "outer counterclockwise, hole clockwise, as GeoJSON wants");
    assert!(matches!(&got.feats[1].geom, Some(G::Polygon(r)) if r.len() == 1));
    assert_eq!(got.feats[2].geom, None);
    assert_eq!(got.feats[0].props["NAME"], "Lake");
    assert_eq!(got.feats[0].props["POP"], json!(12));
    assert_eq!(got.feats[0].props["AREA"], json!(99.5));
    assert_eq!(got.feats[0].props["OK"], json!(true));
    assert_eq!(got.feats[0].props["DAY"], "2024-01-31");
    assert_eq!(got.feats[1].props["OK"], json!(false));
    assert!(got.notes.iter().any(|n| n.contains("GCS_WGS_1984") && n.contains("WGS 84") && !n.contains("isn't")), "{:?}", got.notes);
    // The same set zipped, by the file's own reader.
    let zip = crate::geo_shp::zip_write(&files);
    assert_eq!(import_files(vec![("lakes.zip".into(), zip)], &Options::default()).unwrap().feats.len(), 3);
}

#[test]
fn a_projected_shapefile_is_said_not_to_be_wgs_84() {
    let shp = shp_file(1, &[{
        let mut r = 1i32.to_le_bytes().to_vec();
        r.extend(le_f(500_000.0));
        r.extend(le_f(4_649_776.0));
        r
    }]);
    let prj = "PROJCS[\"WGS_1984_UTM_Zone_32N\",GEOGCS[\"GCS_WGS_1984\",DATUM[\"D_WGS_1984\"]],PROJECTION[\"Transverse_Mercator\"]]";
    let got = import_files(vec![("p.shp".into(), shp), ("p.prj".into(), prj.as_bytes().to_vec())], &Options::default()).unwrap();
    assert!(got.notes.iter().any(|n| n.contains("WGS_1984_UTM_Zone_32N") && n.contains("isn't WGS 84")), "{:?}", got.notes);
    assert_eq!(got.feats[0].geom, Some(G::Point(pt(500_000.0, 4_649_776.0))), "not reprojected");
}

#[test]
fn shapefile_z_and_m_types_read() {
    let line = shp_file(13, &[poly_record(13, &[&[(0.0, 0.0), (1.0, 1.0)]], Some(7.0))]);
    let got = import_files(vec![("l.shp".into(), line)], &Options::default()).unwrap();
    assert_eq!(got.feats[0].geom, Some(G::Line(vec![P::xyz(0.0, 0.0, Some(7.0)), P::xyz(1.0, 1.0, Some(7.0))])));
    let mut pm = 21i32.to_le_bytes().to_vec();
    pm.extend(le_f(3.0));
    pm.extend(le_f(4.0));
    pm.extend(le_f(99.0));
    let got = import_files(vec![("m.shp".into(), shp_file(21, &[pm]))], &Options::default()).unwrap();
    assert_eq!(got.feats[0].geom, Some(G::Point(pt(3.0, 4.0))), "M is dropped");
    let mut pz = 11i32.to_le_bytes().to_vec();
    for v in [3.0, 4.0, 5.0, 0.0] {
        pz.extend(le_f(v));
    }
    let got = import_files(vec![("z.shp".into(), shp_file(11, &[pz]))], &Options::default()).unwrap();
    assert_eq!(got.feats[0].geom, Some(G::Point(P::xyz(3.0, 4.0, Some(5.0)))));
    assert!(import_files(vec![("bad.shp".into(), vec![1, 2, 3])], &Options::default()).is_err());
}

#[test]
fn a_shapefile_round_trips_one_set_per_geometry_type() {
    let feats = sample();
    let out = export(Format::Shapefile, &feats, "mix").unwrap();
    let zip = crate::media::zip::Zip::open(std::sync::Arc::new(out.bytes.clone())).unwrap();
    let mut names = zip.file_names();
    names.sort();
    for set in ["points", "multipoints", "lines", "polygons"] {
        for ext in ["shp", "shx", "dbf", "prj", "cpg"] {
            assert!(names.contains(&format!("mix_{set}.{ext}")), "{names:?}");
        }
    }
    let prj = String::from_utf8(zip.read_path("mix_points.prj").unwrap().unwrap()).unwrap();
    assert!(prj.contains("GCS_WGS_1984"));
    let got = back(Format::Shapefile, &out.bytes);
    assert_eq!(got.feats.len(), 6);
    let by_name = |n: &str| got.feats.iter().find(|f| f.name().as_deref() == Some(n)).unwrap_or_else(|| panic!("{n}"));
    for original in &feats {
        let n = original.name().unwrap();
        assert_eq!(original.geom, by_name(&n).geom, "{n}");
    }
    let berlin = by_name("Berlin");
    assert_eq!(berlin.props["pop"], json!(3_700_000));
    assert_eq!(berlin.props["capital"], json!(true));
    assert_eq!(by_name("Route").props["length"], json!(12.5));
    assert_eq!(berlin.geom, Some(G::Point(P::xyz(13.405, 52.52, Some(34.0)))));
    assert!(!out.notes.is_empty());
    // One kind alone is named plainly.
    let polys: Vec<Feat> = feats.iter().filter(|f| matches!(f.geom, Some(G::Polygon(_)))).cloned().collect();
    let out = export(Format::Shapefile, &polys, "parks").unwrap();
    let zip = crate::media::zip::Zip::open(std::sync::Arc::new(out.bytes)).unwrap();
    assert!(zip.read_path("parks.shp").is_some());
}

#[test]
fn dbf_names_are_cut_to_ten_bytes_and_kept_apart_and_text_stays_utf8() {
    let mut f = Feat::new(G::Point(pt(1.0, 2.0)));
    f.props.insert("a_rather_long_name_one".into(), "Zürich".into());
    f.props.insert("a_rather_long_name_two".into(), json!([1, 2]));
    let out = export(Format::Shapefile, &[f], "n").unwrap();
    let got = back(Format::Shapefile, &out.bytes).feats;
    assert_eq!(got[0].props["a_rather_l"], "Zürich");
    assert_eq!(got[0].props["a_rather_1"], "[1,2]");
}

#[test]
fn xlsx_goes_through_the_data_viewers_reader() {
    let files: Vec<(String, Vec<u8>)> = vec![
        ("xl/workbook.xml".into(), br#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Pins" sheetId="1" r:id="rId1"/></sheets></workbook>"#.to_vec()),
        ("xl/_rels/workbook.xml.rels".into(), br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>"#.to_vec()),
        (
            "xl/worksheets/sheet1.xml".into(),
            br#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>
<row r="1"><c r="A1" t="inlineStr"><is><t>name</t></is></c><c r="B1" t="inlineStr"><is><t>lat</t></is></c><c r="C1" t="inlineStr"><is><t>lng</t></is></c></row>
<row r="2"><c r="A2" t="inlineStr"><is><t>Bern</t></is></c><c r="B2"><v>46.95</v></c><c r="C2"><v>7.44</v></c></row>
<row r="3"><c r="A3" t="inlineStr"><is><t>Zug</t></is></c><c r="B3"><v>47.17</v></c><c r="C3"><v>8.52</v></c></row>
</sheetData></worksheet>"#.to_vec(),
        ),
    ];
    let xlsx = crate::geo_shp::zip_write(&files);
    let got = back(Format::Xlsx, &xlsx);
    assert_eq!(got.feats.len(), 2);
    assert_eq!(got.feats[1].geom, Some(G::Point(pt(8.52, 47.17))));
    assert_eq!(got.feats[1].props["name"], "Zug");
}

#[test]
fn zips_in_files_are_told_apart_and_notes_name_the_file() {
    let feats = sample();
    let kml = export(Format::Kml, &feats[..1], "a").unwrap().bytes;
    let gpx = export(Format::Gpx, &feats[..2], "b").unwrap().bytes;
    let zip = crate::geo_shp::zip_write(&[("a.kml".into(), kml.clone()), ("b.gpx".into(), gpx.clone())]);
    let got = import_files(vec![("both.zip".into(), zip)], &Options::default()).unwrap();
    assert_eq!(got.feats.len(), 3);
    let got = import_files(vec![("a.kml".into(), kml), ("b.gpx".into(), gpx), ("c.txt".into(), b"nothing here at all, really".to_vec())], &Options::default()).unwrap();
    assert_eq!(got.feats.len(), 3);
    assert!(got.notes.iter().any(|n| n.contains("c.txt")));
    assert!(import_files(vec![("c.txt".into(), b"hello world".to_vec())], &Options::default()).is_err());
}

#[test]
fn sniffing_tells_formats_apart_by_name_and_content() {
    assert_eq!(sniff("x.KML", b""), Some(Format::Kml));
    assert_eq!(sniff("x.txt", b"<?xml version=\"1.0\"?><gpx version=\"1.1\">"), Some(Format::Gpx));
    assert_eq!(sniff("x.xml", b"<osm version=\"0.6\">"), Some(Format::Osm));
    assert_eq!(sniff("x.json", br#"{"type":"Topology","objects":{}}"#), Some(Format::TopoJson));
    assert_eq!(sniff("x.json", br#"{"type":"FeatureCollection","features":[]}"#), Some(Format::GeoJson));
    assert_eq!(sniff("x.txt", b"POINT (1 2)"), Some(Format::Wkt));
    assert_eq!(sniff("x.txt", b"lat,lon\n1,2\n"), Some(Format::Csv));
    assert_eq!(sniff("x.txt", b"_p~iF~ps|U_ulLnnqC_mqNvxq`@"), Some(Format::Polyline));
    assert!(is_map_name("a/b.GPX") && is_map_name("c.shp") && !is_map_name("c.json") && !is_map_name("c.csv"));
}

#[test]
fn pasted_text_makes_points_boxes_wkt_polylines_and_geojson() {
    let p = from_pasted("52.52, 13.405").unwrap();
    assert_eq!(p.feats[0].geom, Some(G::Point(pt(13.405, 52.52))));
    let b = from_pasted("5,45,10,48").unwrap();
    let Some(G::Polygon(r)) = &b.feats[0].geom else { panic!() };
    assert_eq!(r[0].len(), 5);
    assert_eq!(r[0][0], pt(5.0, 45.0));
    assert_eq!(r[0][2], pt(10.0, 48.0));
    assert_eq!(from_pasted("LINESTRING (0 0, 1 1)").unwrap().feats.len(), 1);
    assert_eq!(from_pasted("{\"type\":\"Point\",\"coordinates\":[1,2]}").unwrap().feats[0].geom, Some(G::Point(pt(1.0, 2.0))));
    assert_eq!(from_pasted("52.5 13.4\n48.1 11.6").unwrap().feats.len(), 2);
    assert!(from_pasted("_p~iF~ps|U_ulLnnqC_mqNvxq`@").is_some());
    assert!(from_pasted("just some words").is_none());
}

/// A JPEG with EXIF holding a GPS position and direction, built by hand.
fn gps_jpeg(lat_ref: u8, lon_ref: u8) -> Vec<u8> {
    let mut t: Vec<u8> = b"II*\0".to_vec();
    t.extend(8u32.to_le_bytes());
    // IFD0: one entry, the GPS IFD pointer.
    t.extend(1u16.to_le_bytes());
    t.extend(0x8825u16.to_le_bytes());
    t.extend(4u16.to_le_bytes());
    t.extend(1u32.to_le_bytes());
    t.extend(26u32.to_le_bytes());
    t.extend(0u32.to_le_bytes());
    // GPS IFD at 26: 5 entries (ref, lat, ref, lon, direction), then the rationals.
    let entries = 5u32;
    let data = 26 + 2 + entries * 12 + 4;
    t.extend((entries as u16).to_le_bytes());
    let entry = |t: &mut Vec<u8>, tag: u16, ty: u16, count: u32, val: [u8; 4]| {
        t.extend(tag.to_le_bytes());
        t.extend(ty.to_le_bytes());
        t.extend(count.to_le_bytes());
        t.extend(val);
    };
    entry(&mut t, 1, 2, 2, [lat_ref, 0, 0, 0]);
    entry(&mut t, 2, 5, 3, data.to_le_bytes());
    entry(&mut t, 3, 2, 2, [lon_ref, 0, 0, 0]);
    entry(&mut t, 4, 5, 3, (data + 24).to_le_bytes());
    entry(&mut t, 0x11, 5, 1, (data + 48).to_le_bytes());
    t.extend(0u32.to_le_bytes());
    for (n, d) in [(46u32, 1u32), (30, 1), (1200, 100), (7, 1), (15, 1), (0, 1), (905, 10)] {
        t.extend(n.to_le_bytes());
        t.extend(d.to_le_bytes());
    }
    let mut payload = b"Exif\0\0".to_vec();
    payload.extend(t);
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1];
    out.extend(((payload.len() + 2) as u16).to_be_bytes());
    out.extend(payload);
    out.extend([0xFF, 0xD9]);
    out
}

#[test]
fn photo_locations_become_named_points_with_direction() {
    let files = vec![("holiday/IMG_001.jpg".to_string(), gps_jpeg(b'N', b'E')), ("IMG_002.JPG".to_string(), gps_jpeg(b'S', b'W')), ("none.jpg".to_string(), vec![0xFF, 0xD8, 0xFF, 0xD9])];
    let got = import_files(files, &Options::default()).unwrap();
    assert_eq!(got.feats.len(), 2);
    let Some(G::Point(p)) = &got.feats[0].geom else { panic!() };
    assert!((p.y - 46.503333).abs() < 1e-5 && (p.x - 7.25).abs() < 1e-9, "{p:?}");
    assert_eq!(got.feats[0].props["name"], "IMG_001.jpg");
    assert_eq!(got.feats[0].props["direction"], json!(90.5));
    let Some(G::Point(q)) = &got.feats[1].geom else { panic!() };
    assert!(q.y < 0.0 && q.x < 0.0, "south and west are negative");
    assert!(got.notes.iter().any(|n| n.contains('1')), "the picture with no location is mentioned");
}

#[test]
fn the_zip_writer_makes_archives_the_reader_opens() {
    let big = "abc".repeat(1000).into_bytes();
    let zip = crate::geo_shp::zip_write(&[("a.txt".into(), b"x".to_vec()), ("dir/b.txt".into(), big.clone())]);
    let z = crate::media::zip::Zip::open(std::sync::Arc::new(zip)).unwrap();
    assert_eq!(z.read_path("a.txt").unwrap().unwrap(), b"x");
    assert_eq!(z.read_path("dir/b.txt").unwrap().unwrap(), big);
}

#[test]
fn exports_that_cant_make_sense_say_so() {
    assert!(export(Format::Photos, &sample(), "x").is_err());
    assert!(export(Format::Shapefile, &[Feat::default()], "x").is_err());
}

#[test]
fn pasted_geojson_wkt_and_coordinates_become_features_and_comments_do_not_matter() {
    // GeoJSON, with and without notes in it, and a feature alone, a bare geometry and a collection.
    let plain = from_pasted(r#"{"type":"Feature","properties":{"name":"x"},"geometry":{"type":"Point","coordinates":[1,2,30]}}"#).unwrap();
    assert_eq!(plain.feats.len(), 1);
    assert_eq!(plain.feats[0].geom, Some(G::Point(P::xyz(1.0, 2.0, Some(30.0)))));
    let noted = from_pasted("// copied from my notes\n{\"type\":\"FeatureCollection\", /* two */ \"features\":[\n {\"type\":\"Feature\",\"properties\":{},\"geometry\":{\"type\":\"Point\",\"coordinates\":[1,2]}}, // one\n {\"type\":\"Feature\",\"properties\":{},\"geometry\":{\"type\":\"Point\",\"coordinates\":[3,4]}}, // two, with a comma left over\n]}").unwrap();
    assert_eq!(noted.feats.len(), 2);
    assert_eq!(from_pasted(r#"{"type":"Point","coordinates":[5,6]}"#).unwrap().feats.len(), 1);
    // WKT, several lines of places, a lone place and a box.
    let wkt = from_pasted("POLYGON ((0 0, 4 0, 4 4, 0 0))").unwrap();
    assert!(matches!(wkt.feats[0].geom, Some(G::Polygon(_))));
    assert_eq!(from_pasted("52.52, 13.405\n48.85, 2.35").unwrap().feats.len(), 2);
    let one = from_pasted("52.52, 13.405").unwrap();
    assert_eq!(one.feats[0].geom, Some(G::Point(P::new(13.405, 52.52))), "latitude first, as people write it");
    assert!(matches!(from_pasted("5,45,10,48").unwrap().feats[0].geom, Some(G::Polygon(_))));
    // Rubbish is no places.
    assert!(from_pasted("hello there, this is not a place").is_none());
    assert!(from_pasted("   ").is_none());
    assert!(from_pasted("{\"type\": \"person\"}").is_none());
}

#[test]
fn comments_and_trailing_commas_come_out_of_json_without_touching_strings() {
    let t = "{\n // a note\n \"url\": \"http://x.test/a//b\", /* gone */ \"s\": \"a /* kept */\",\n \"l\": [1, 2, ],\n}";
    let v: serde_json::Value = serde_json::from_str(&strip_json_comments(t)).unwrap();
    assert_eq!(v["url"], "http://x.test/a//b");
    assert_eq!(v["s"], "a /* kept */");
    assert_eq!(v["l"], serde_json::json!([1, 2]));
    // Line breaks stay, so errors would still be on the right line.
    assert_eq!(strip_json_comments("a /* x\ny */ b\n// c\nd").matches('\n').count(), 3);
}
