//! Maps in and out of GeoJSON: the shared pieces and the plain-text formats. Every reader makes `Feat`s (a geometry,
//! properties and an id: GeoJSON's own shape), and every writer takes them. No window here (see `geo_io_host`).
//!
//! Here: the geometry types, reading GeoJSON itself, GeoJSONL, CSV/TSV and workbooks with latitude and longitude
//! columns, encoded polylines, and the dispatch by file name (`import_files`, `export`). Elsewhere: `geo_wkt` (WKT and
//! WKB), `geo_topo` (TopoJSON), `geo_xml` (KML, KMZ, GPX, TCX, OSM), `geo_shp` (Shapefile and the ZIP writer) and
//! `geo_photos` (EXIF locations).

use crate::i18n::{tf, tr};
use serde_json::{Map, Number, Value};

/// A position: longitude, latitude and maybe altitude.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct P {
    pub x: f64,
    pub y: f64,
    pub z: Option<f64>,
}

impl P {
    pub fn new(x: f64, y: f64) -> P {
        P { x, y, z: None }
    }
    pub fn xyz(x: f64, y: f64, z: Option<f64>) -> P {
        P { x, y, z }
    }
    fn to_json(self) -> Value {
        let mut v = vec![num(self.x), num(self.y)];
        if let Some(z) = self.z {
            v.push(num(z));
        }
        Value::Array(v)
    }
    fn from_json(v: &Value) -> Option<P> {
        let a = v.as_array()?;
        let (x, y) = (a.first()?.as_f64()?, a.get(1)?.as_f64()?);
        Some(P { x, y, z: a.get(2).and_then(Value::as_f64) })
    }
}

/// A number as JSON, rounded to 9 places so arithmetic noise doesn't show.
pub fn num(v: f64) -> Value {
    let r = (v * 1e9).round() / 1e9;
    let r = if r == 0.0 { 0.0 } else { r };
    if r.fract() == 0.0 && r.abs() < 1e15 { Value::Number(Number::from(r as i64)) } else { Number::from_f64(r).map_or(Value::Null, Value::Number) }
}

#[derive(Clone, Debug, PartialEq)]
pub enum G {
    Point(P),
    MultiPoint(Vec<P>),
    Line(Vec<P>),
    MultiLine(Vec<Vec<P>>),
    Polygon(Vec<Vec<P>>),
    MultiPolygon(Vec<Vec<Vec<P>>>),
    Collection(Vec<G>),
}

fn pts(v: &Value) -> Option<Vec<P>> {
    v.as_array()?.iter().map(P::from_json).collect()
}
fn rings(v: &Value) -> Option<Vec<Vec<P>>> {
    v.as_array()?.iter().map(pts).collect()
}
fn jpts(p: &[P]) -> Value {
    Value::Array(p.iter().map(|p| p.to_json()).collect())
}
fn jrings(r: &[Vec<P>]) -> Value {
    Value::Array(r.iter().map(|p| jpts(p)).collect())
}

impl G {
    pub fn type_name(&self) -> &'static str {
        match self {
            G::Point(_) => "Point",
            G::MultiPoint(_) => "MultiPoint",
            G::Line(_) => "LineString",
            G::MultiLine(_) => "MultiLineString",
            G::Polygon(_) => "Polygon",
            G::MultiPolygon(_) => "MultiPolygon",
            G::Collection(_) => "GeometryCollection",
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("type".into(), self.type_name().into());
        match self {
            G::Collection(g) => {
                m.insert("geometries".into(), Value::Array(g.iter().map(G::to_json).collect()));
            }
            _ => {
                let c = match self {
                    G::Point(p) => p.to_json(),
                    G::MultiPoint(p) | G::Line(p) => jpts(p),
                    G::MultiLine(r) | G::Polygon(r) => jrings(r),
                    G::MultiPolygon(p) => Value::Array(p.iter().map(|r| jrings(r)).collect()),
                    G::Collection(_) => Value::Null,
                };
                m.insert("coordinates".into(), c);
            }
        }
        Value::Object(m)
    }

    pub fn from_json(v: &Value) -> Option<G> {
        let kind = v.get("type")?.as_str()?;
        if kind == "GeometryCollection" {
            return Some(G::Collection(v.get("geometries")?.as_array()?.iter().filter_map(G::from_json).collect()));
        }
        let c = v.get("coordinates")?;
        Some(match kind {
            "Point" => G::Point(P::from_json(c)?),
            "MultiPoint" => G::MultiPoint(pts(c)?),
            "LineString" => G::Line(pts(c)?),
            "MultiLineString" => G::MultiLine(rings(c)?),
            "Polygon" => G::Polygon(rings(c)?),
            "MultiPolygon" => G::MultiPolygon(c.as_array()?.iter().map(rings).collect::<Option<_>>()?),
            _ => return None,
        })
    }

    /// Several geometries as one: Multi* if they are all alike, else a collection. One alone stays as it is.
    pub fn join(mut parts: Vec<G>) -> Option<G> {
        match parts.len() {
            0 => None,
            1 => parts.pop(),
            _ if parts.iter().all(|g| matches!(g, G::Point(_))) => Some(G::MultiPoint(parts.iter().filter_map(|g| if let G::Point(p) = g { Some(*p) } else { None }).collect())),
            _ if parts.iter().all(|g| matches!(g, G::Line(_))) => Some(G::MultiLine(parts.into_iter().filter_map(|g| if let G::Line(l) = g { Some(l) } else { None }).collect())),
            _ if parts.iter().all(|g| matches!(g, G::Polygon(_))) => Some(G::MultiPolygon(parts.into_iter().filter_map(|g| if let G::Polygon(l) = g { Some(l) } else { None }).collect())),
            _ => Some(G::Collection(parts)),
        }
    }

    /// Every position, in order.
    pub fn positions(&self) -> Vec<P> {
        match self {
            G::Point(p) => vec![*p],
            G::MultiPoint(p) | G::Line(p) => p.clone(),
            G::MultiLine(r) | G::Polygon(r) => r.iter().flatten().copied().collect(),
            G::MultiPolygon(p) => p.iter().flatten().flatten().copied().collect(),
            G::Collection(g) => g.iter().flat_map(G::positions).collect(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Feat {
    pub geom: Option<G>,
    pub props: Map<String, Value>,
    pub id: Option<Value>,
}

impl Feat {
    pub fn new(geom: G) -> Feat {
        Feat { geom: Some(geom), props: Map::new(), id: None }
    }
    pub fn with(mut self, key: &str, v: impl Into<Value>) -> Feat {
        self.props.insert(key.to_string(), v.into());
        self
    }
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("type".into(), "Feature".into());
        if let Some(id) = &self.id {
            m.insert("id".into(), id.clone());
        }
        m.insert("properties".into(), if self.props.is_empty() { Value::Null } else { Value::Object(self.props.clone()) });
        m.insert("geometry".into(), self.geom.as_ref().map_or(Value::Null, G::to_json));
        Value::Object(m)
    }
    /// The `name` or `title` property, if it has one.
    #[cfg(test)]
    pub fn name(&self) -> Option<String> {
        ["name", "Name", "title", "label"].iter().find_map(|k| self.props.get(*k)).map(text_of).filter(|s| !s.is_empty())
    }
}

/// A property value as plain text.
pub fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// A FeatureCollection, written out over many lines.
pub fn collection_text(feats: &[Feat]) -> String {
    let mut m = Map::new();
    m.insert("type".into(), "FeatureCollection".into());
    m.insert("features".into(), Value::Array(feats.iter().map(Feat::to_json).collect()));
    let mut s = serde_json::to_string_pretty(&Value::Object(m)).unwrap_or_default();
    s.push('\n');
    s
}

/// What a reader found, and what the person should be told about it (already translated).
#[derive(Clone, Debug, Default)]
pub struct Imported {
    pub feats: Vec<Feat>,
    pub notes: Vec<String>,
    /// Pictures with a place (GeoTIFFs): laid on the map rather than added to the text.
    pub rasters: Vec<crate::geo_tiff::GeoRaster>,
}

impl Imported {
    pub fn of(feats: Vec<Feat>) -> Imported {
        Imported { feats, notes: Vec::new(), rasters: Vec::new() }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// GeoJSON and GeoJSONL

pub fn feat_from_value(v: &Value) -> Option<Feat> {
    match v.get("type")?.as_str()? {
        "Feature" => {
            let geom = v.get("geometry").and_then(G::from_json);
            let props = v.get("properties").and_then(Value::as_object).cloned().unwrap_or_default();
            Some(Feat { geom, props, id: v.get("id").cloned() })
        }
        _ => G::from_json(v).map(Feat::new),
    }
}

/// Features of GeoJSON text: a FeatureCollection, a Feature, a bare geometry, or an array of those.
/// JSON with the `//` and `/* */` comments and trailing commas that hand-written GeoJSON often has taken out (inside
/// strings nothing is touched). Line breaks stay where they were.
pub fn strip_json_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if c == '\\' {
                out.extend(chars.next());
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                in_string = true;
                out.push(c);
            }
            ('/', Some('/')) => {
                while chars.peek().is_some_and(|n| *n != '\n') {
                    chars.next();
                }
            }
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for n in chars.by_ref() {
                    if n == '\n' {
                        out.push('\n');
                    }
                    if last == '*' && n == '/' {
                        break;
                    }
                    last = n;
                }
            }
            _ => out.push(c),
        }
    }
    // A comma before a closing bracket.
    let bytes: Vec<char> = out.chars().collect();
    let mut cleaned = String::with_capacity(bytes.len());
    let mut in_string = false;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if in_string {
            cleaned.push(c);
            if c == '\\' && i + 1 < bytes.len() {
                i += 1;
                cleaned.push(bytes[i]);
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
            cleaned.push(c);
        } else if c == ',' && bytes[i + 1..].iter().find(|n| !n.is_whitespace()).is_some_and(|n| matches!(n, ']' | '}')) {
            // dropped
        } else {
            cleaned.push(c);
        }
        i += 1;
    }
    cleaned
}

pub fn read_geojson(text: &str) -> Result<Vec<Feat>, String> {
    let plain = text.trim_start_matches('\u{FEFF}');
    let v: Value = match serde_json::from_str(plain) {
        Ok(v) => v,
        // Comments are not JSON, but a map file may have them.
        Err(first) => serde_json::from_str(&strip_json_comments(plain)).map_err(|_| tf!("That isn't JSON: {first}"))?,
    };
    let mut out = Vec::new();
    collect(&v, &mut out);
    if out.is_empty() {
        return Err(tr("There are no GeoJSON features in that.").to_string());
    }
    Ok(out)
}

fn collect(v: &Value, out: &mut Vec<Feat>) {
    match v {
        Value::Array(a) => a.iter().for_each(|x| collect(x, out)),
        Value::Object(_) if v.get("type").and_then(Value::as_str) == Some("FeatureCollection") => {
            if let Some(a) = v.get("features") {
                collect(a, out);
            }
        }
        _ => out.extend(feat_from_value(v)),
    }
}

fn read_jsonl(text: &str) -> Result<Imported, String> {
    let (mut feats, mut bad) = (Vec::new(), 0);
    for line in text.split('\n') {
        let line = line.trim_matches(|c: char| c.is_whitespace() || c == '\u{1E}' || c == '\u{FEFF}');
        if line.is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(line) {
            Ok(v) => {
                let before = feats.len();
                collect(&v, &mut feats);
                if feats.len() == before {
                    bad += 1;
                }
            }
            Err(_) => bad += 1,
        }
    }
    if feats.is_empty() {
        return Err(tr("There are no GeoJSON features on any line.").to_string());
    }
    let mut out = Imported::of(feats);
    if bad > 0 {
        out.notes.push(tf!("{bad} lines were not features and were skipped."));
    }
    Ok(out)
}

fn write_jsonl(feats: &[Feat]) -> String {
    feats.iter().map(|f| f.to_json().to_string() + "\n").collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Tables: CSV, TSV and what the data viewer reads from workbooks

/// Splits delimited text into rows (quotes, doubled quotes, line breaks in quotes).
pub fn split_csv(text: &str, delim: char) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell, mut quoted, mut was_quoted) = (Vec::new(), Vec::new(), String::new(), false, false);
    let mut chars = text.trim_start_matches('\u{FEFF}').chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    cell.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
        } else if c == '"' && cell.is_empty() {
            quoted = true;
            was_quoted = true;
        } else if c == delim {
            row.push(std::mem::take(&mut cell));
            was_quoted = false;
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut cell));
            if !(row.len() == 1 && row[0].is_empty() && !was_quoted) {
                rows.push(std::mem::take(&mut row));
            } else {
                row.clear();
            }
            was_quoted = false;
        } else {
            cell.push(c);
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

fn delimiter(text: &str) -> char {
    let head: String = text.lines().take(5).collect::<Vec<_>>().join("\n");
    [',', ';', '\t', '|'].into_iter().max_by_key(|d| head.matches(*d).count()).unwrap_or(',')
}

/// Text as the JSON value it looks like: a plain number stays a number (not one with a leading zero, which is a code).
pub fn infer(s: &str) -> Value {
    let t = s.trim();
    let digits = t.trim_start_matches('-');
    let code = digits.len() > 1 && digits.starts_with('0') && !digits.starts_with("0.");
    if !t.is_empty()
        && !code
        && !t.starts_with('+')
        && t.chars().all(|c| c.is_ascii_digit() || matches!(c, '-' | '.' | 'e' | 'E' | '+'))
        && let Ok(n) = t.parse::<f64>()
        && n.is_finite()
    {
        if let Ok(i) = t.parse::<i64>() {
            return Value::Number(Number::from(i));
        }
        return Number::from_f64(n).map_or_else(|| Value::String(s.to_string()), Value::Number);
    }
    Value::String(s.to_string())
}

fn as_number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().replace(',', ".").parse().ok(),
        _ => None,
    }
}

const LATS: [&str; 7] = ["lat", "latitude", "lat_deg", "y", "ycoord", "y_coord", "latitude_deg"];
const LONS: [&str; 9] = ["lon", "lng", "long", "longitude", "lon_deg", "x", "xcoord", "x_coord", "longitude_deg"];
const ALTS: [&str; 5] = ["alt", "altitude", "ele", "elevation", "z"];
const WKTS: [&str; 5] = ["wkt", "geometry", "the_geom", "geom", "shape"];

fn find_col(header: &[String], names: &[&str]) -> Option<usize> {
    let low: Vec<String> = header.iter().map(|h| h.trim().to_lowercase()).collect();
    names.iter().find_map(|n| low.iter().position(|h| h == n))
}

/// Which columns carry the place, as the reader would pick them: (latitude, longitude, WKT).
pub fn guess_columns(header: &[String]) -> (Option<usize>, Option<usize>, Option<usize>) {
    (find_col(header, &LATS), find_col(header, &LONS), find_col(header, &WKTS))
}

/// The column names of delimited text, for choosing which are latitude and longitude.
pub fn csv_header(text: &str) -> Vec<String> {
    split_csv(text, delimiter(text)).into_iter().next().unwrap_or_default()
}

/// Which columns to take as the place; None for each finds them by name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Columns {
    pub lat: Option<usize>,
    pub lon: Option<usize>,
}

/// Features from a header and rows of values. Latitude and longitude (found by name or given), or a WKT column.
pub fn table_features(header: &[String], rows: &[Vec<Value>], chosen: &Columns) -> Result<Imported, String> {
    let (lat, lon, wkt) = guess_columns(header);
    let (lat, lon) = (chosen.lat.or(lat), chosen.lon.or(lon));
    let alt = find_col(header, &ALTS).filter(|a| Some(*a) != lat && Some(*a) != lon);
    let by_wkt = lat.is_none() || lon.is_none();
    if by_wkt && wkt.is_none() {
        return Err(tr("No latitude and longitude columns were found. Name them lat and lon (or latitude and longitude), or choose them, or give a WKT column.").to_string());
    }
    let mut out = Imported::default();
    let mut skipped = 0;
    for row in rows {
        let cell = |i: usize| row.get(i).cloned().unwrap_or(Value::Null);
        let geom = if by_wkt {
            let w = text_of(&cell(wkt.unwrap_or(0)));
            crate::geo_wkt::parse_one(&w)
        } else {
            match (as_number(&cell(lat.unwrap_or(0))), as_number(&cell(lon.unwrap_or(0)))) {
                (Some(y), Some(x)) if y.abs() <= 90.0 && x.abs() <= 360.0 => Some(G::Point(P::xyz(x, y, alt.and_then(|a| as_number(&cell(a)))))),
                _ => None,
            }
        };
        let Some(geom) = geom else {
            if row.iter().any(|v| !text_of(v).is_empty()) {
                skipped += 1;
            }
            continue;
        };
        let mut f = Feat::new(geom);
        for (i, h) in header.iter().enumerate() {
            if Some(i) == lat && !by_wkt || Some(i) == lon && !by_wkt || Some(i) == wkt && by_wkt || (Some(i) == alt && !by_wkt) || h.trim().is_empty() {
                continue;
            }
            let v = cell(i);
            if !matches!(&v, Value::Null) && !matches!(&v, Value::String(s) if s.is_empty()) {
                f.props.insert(h.trim().to_string(), v);
            }
        }
        out.feats.push(f);
    }
    if out.feats.is_empty() {
        return Err(tr("No row had a place that could be read.").to_string());
    }
    if skipped > 0 {
        out.notes.push(tf!("{skipped} rows had no readable place and were skipped."));
    }
    Ok(out)
}

pub fn read_csv(text: &str, chosen: &Columns) -> Result<Imported, String> {
    let mut rows = split_csv(text, delimiter(text));
    if rows.is_empty() {
        return Err(tr("The file is empty.").to_string());
    }
    let header = rows.remove(0);
    let rows: Vec<Vec<Value>> = rows.iter().map(|r| r.iter().map(|c| infer(c)).collect()).collect();
    table_features(&header, &rows, chosen)
}

fn read_workbook(bytes: Vec<u8>, chosen: &Columns) -> Result<Imported, String> {
    use crate::data_table::Cell;
    let sheets = crate::xlsx::read(bytes)?;
    let mut last = Err(tr("The workbook has no sheets with a place in them.").to_string());
    for (name, t) in sheets {
        let header: Vec<String> = t.columns.iter().map(|c| c.name.clone()).collect();
        let rows: Vec<Vec<Value>> = t
            .rows
            .iter()
            .map(|r| {
                r.iter()
                    .map(|c| match c {
                        Cell::Null => Value::Null,
                        Cell::Text(s) => Value::String(s.clone()),
                        Cell::Int(i) => Value::Number(Number::from(*i)),
                        Cell::Real(x) => Number::from_f64(*x).map_or(Value::Null, Value::Number),
                        Cell::Bool(b) => Value::Bool(*b),
                        Cell::Bytes(_) => Value::Null,
                    })
                    .collect()
            })
            .collect();
        match table_features(&header, &rows, chosen) {
            Ok(mut ok) => {
                ok.notes.push(tf!("Read from the sheet {name}."));
                return Ok(ok);
            }
            Err(e) => last = Err(e),
        }
    }
    last
}

fn csv_field(s: &str, delim: char) -> String {
    if s.contains(delim) || s.contains('"') || s.contains('\n') || s.contains('\r') { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

/// CSV: points as `lat` and `lon` (and `alt` if any has one), everything else as WKT in a `wkt` column.
fn write_csv(feats: &[Feat]) -> (String, Vec<String>) {
    let all_points = feats.iter().all(|f| matches!(f.geom, Some(G::Point(_))));
    let any_z = feats.iter().any(|f| matches!(&f.geom, Some(G::Point(p)) if p.z.is_some()));
    let mut keys: Vec<String> = Vec::new();
    for f in feats {
        for k in f.props.keys() {
            if !keys.contains(k) {
                keys.push(k.clone());
            }
        }
    }
    keys.retain(|k| !(all_points && (LATS.contains(&k.to_lowercase().as_str()) || LONS.contains(&k.to_lowercase().as_str()))) && !(!all_points && k.to_lowercase() == "wkt"));
    let mut head: Vec<String> = if all_points { vec!["lon".into(), "lat".into()] } else { vec!["wkt".into()] };
    if all_points && any_z {
        head.push("alt".into());
    }
    head.extend(keys.iter().cloned());
    let mut s = head.iter().map(|h| csv_field(h, ',')).collect::<Vec<_>>().join(",") + "\n";
    let mut notes = Vec::new();
    for f in feats {
        let mut cells: Vec<String> = Vec::new();
        match (&f.geom, all_points) {
            (Some(G::Point(p)), true) => {
                cells.push(num(p.x).to_string());
                cells.push(num(p.y).to_string());
                if any_z {
                    cells.push(p.z.map(|z| num(z).to_string()).unwrap_or_default());
                }
            }
            (Some(g), false) => cells.push(crate::geo_wkt::write(g)),
            _ => cells.push(String::new()),
        }
        for k in &keys {
            cells.push(match f.props.get(k) {
                Some(Value::String(t)) => t.clone(),
                Some(Value::Null) | None => String::new(),
                Some(v) => v.to_string(),
            });
        }
        s.push_str(&cells.iter().map(|c| csv_field(c, ',')).collect::<Vec<_>>().join(","));
        s.push('\n');
    }
    if !all_points {
        notes.push(tr("Points are written as WKT in the wkt column because the file holds more than points.").to_string());
    }
    (s, notes)
}

// ---------------------------------------------------------------------------------------------------------------
// Encoded polylines (Google's algorithm; latitude comes first in the text)

pub fn polyline_decode(s: &str, precision: u32) -> Option<Vec<P>> {
    let scale = 10f64.powi(precision as i32);
    let b = s.as_bytes();
    let (mut i, mut lat, mut lon, mut out) = (0usize, 0i64, 0i64, Vec::new());
    let next = |i: &mut usize| -> Option<i64> {
        let (mut shift, mut result) = (0u32, 0i64);
        loop {
            let c = i64::from(*b.get(*i)?) - 63;
            *i += 1;
            if !(0..64).contains(&c) || shift > 60 {
                return None;
            }
            result |= (c & 0x1F) << shift;
            shift += 5;
            if c < 0x20 {
                break;
            }
        }
        Some(if result & 1 != 0 { !(result >> 1) } else { result >> 1 })
    };
    while i < b.len() {
        lat += next(&mut i)?;
        lon += next(&mut i)?;
        out.push(P::new(lon as f64 / scale, lat as f64 / scale));
    }
    Some(out)
}

pub fn polyline_encode(line: &[P], precision: u32) -> String {
    let scale = 10f64.powi(precision as i32);
    let (mut s, mut plat, mut plon) = (String::new(), 0i64, 0i64);
    let mut put = |v: i64| {
        let mut v = if v < 0 { !(v << 1) } else { v << 1 };
        while v >= 0x20 {
            s.push((((0x20 | (v & 0x1F)) + 63) as u8) as char);
            v >>= 5;
        }
        s.push(((v + 63) as u8) as char);
    };
    for p in line {
        let (la, lo) = ((p.y * scale).round() as i64, (p.x * scale).round() as i64);
        put(la - plat);
        put(lo - plon);
        (plat, plon) = (la, lo);
    }
    s
}

fn read_polylines(text: &str, precision: Option<u32>) -> Result<Imported, String> {
    let mut feats = Vec::new();
    let mut used = 5;
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let line = line.trim_matches('"');
        let ok = |l: &[P]| l.len() > 1 && l.iter().all(|p| p.y.abs() <= 90.0 && p.x.abs() <= 180.0);
        let choice = match precision {
            Some(p) => polyline_decode(line, p),
            None => polyline_decode(line, 5).filter(|l| ok(l)).or_else(|| {
                used = 6;
                polyline_decode(line, 6).filter(|l| ok(l))
            }),
        };
        let l = choice.filter(|l| !l.is_empty()).ok_or_else(|| tr("That isn't an encoded polyline.").to_string())?;
        feats.push(if l.len() == 1 { Feat::new(G::Point(l[0])) } else { Feat::new(G::Line(l)) });
    }
    if feats.is_empty() {
        return Err(tr("There is no polyline in that.").to_string());
    }
    let mut out = Imported::of(feats);
    out.notes.push(tf!("Read as precision {used}."));
    Ok(out)
}

fn write_polylines(feats: &[Feat], precision: u32) -> (String, Vec<String>) {
    let (mut s, mut skipped) = (String::new(), 0);
    fn lines(g: &G, out: &mut Vec<Vec<P>>, skipped: &mut usize) {
        match g {
            G::Line(l) => out.push(l.clone()),
            G::MultiLine(m) => out.extend(m.iter().cloned()),
            G::Collection(c) => c.iter().for_each(|g| lines(g, out, skipped)),
            _ => *skipped += 1,
        }
    }
    for f in feats {
        let mut out = Vec::new();
        if let Some(g) = &f.geom {
            lines(g, &mut out, &mut skipped);
        }
        for l in out {
            s.push_str(&polyline_encode(&l, precision));
            s.push('\n');
        }
    }
    let notes = if skipped > 0 { vec![tf!("{skipped} features that are not lines were left out; a polyline is a line.")] } else { Vec::new() };
    (s, notes)
}

// ---------------------------------------------------------------------------------------------------------------
// Dispatch

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    GeoJson,
    GeoJsonL,
    Kml,
    Kmz,
    Gpx,
    Tcx,
    Csv,
    Xlsx,
    Wkt,
    TopoJson,
    Polyline,
    Osm,
    Shapefile,
    Photos,
    FlatGeobuf,
    /// A transit feed: a ZIP of stops, shapes and timetables.
    Gtfs,
    /// A picture with a place on the Earth.
    GeoTiff,
}

impl Format {
    pub fn label(self) -> String {
        match self {
            Format::GeoJson => "GeoJSON",
            Format::GeoJsonL => "GeoJSONL",
            Format::Kml => "KML",
            Format::Kmz => "KMZ",
            Format::Gpx => "GPX",
            Format::Tcx => "TCX",
            Format::Csv => "CSV",
            Format::Xlsx => "XLSX",
            Format::Wkt => "WKT",
            Format::TopoJson => "TopoJSON",
            Format::Polyline => "Encoded polyline",
            Format::Osm => "OSM XML",
            Format::Shapefile => "Shapefile (ZIP)",
            Format::Photos => "Photo locations",
            Format::FlatGeobuf => "FlatGeobuf",
            Format::Gtfs => "GTFS transit feed",
            Format::GeoTiff => "GeoTIFF",
        }
        .to_string()
    }
    pub fn ext(self) -> &'static str {
        match self {
            Format::GeoJson => "geojson",
            Format::GeoJsonL => "geojsonl",
            Format::Kml => "kml",
            Format::Kmz => "kmz",
            Format::Gpx => "gpx",
            Format::Tcx => "tcx",
            Format::Csv => "csv",
            Format::Xlsx => "xlsx",
            Format::Wkt => "wkt",
            Format::TopoJson => "topojson",
            Format::Polyline => "txt",
            Format::Osm => "osm",
            Format::Shapefile => "zip",
            Format::Photos => "jpg",
            Format::FlatGeobuf => "fgb",
            Format::Gtfs => "zip",
            Format::GeoTiff => "tif",
        }
    }
}

/// What can be written.
pub const EXPORTS: [Format; 10] = [Format::GeoJson, Format::GeoJsonL, Format::Kml, Format::Kmz, Format::Gpx, Format::Csv, Format::Wkt, Format::TopoJson, Format::Polyline, Format::Shapefile];

/// The endings File, Open offers to turn into a map.
pub const OPEN_AS_MAP: [&str; 9] = ["kml", "kmz", "gpx", "tcx", "shp", "topojson", "wkt", "osm", "fgb"];

fn ext_of(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default()
}

pub fn is_map_name(name: &str) -> bool {
    OPEN_AS_MAP.contains(&ext_of(name).as_str())
}

/// The format of a file by its name and then by what's in it. None if it doesn't look like any.
pub fn sniff(name: &str, bytes: &[u8]) -> Option<Format> {
    let e = ext_of(name);
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).to_string();
    let trimmed = head.trim_start_matches('\u{FEFF}').trim_start();
    match e.as_str() {
        "kml" => return Some(Format::Kml),
        "kmz" => return Some(Format::Kmz),
        "gpx" => return Some(Format::Gpx),
        "tcx" => return Some(Format::Tcx),
        "osm" => return Some(Format::Osm),
        "shp" => return Some(Format::Shapefile),
        "fgb" => return Some(Format::FlatGeobuf),
        "tif" | "tiff" if crate::geo_tiff::is_georeferenced(bytes) => return Some(Format::GeoTiff),
        "wkt" | "ewkt" => return Some(Format::Wkt),
        "geojsonl" | "ndjson" | "jsonl" | "geojsonseq" => return Some(Format::GeoJsonL),
        "csv" | "tsv" | "tab" | "psv" => return Some(Format::Csv),
        "xlsx" | "xlsm" => return Some(Format::Xlsx),
        "jpg" | "jpeg" | "tif" | "tiff" | "heic" | "heif" | "png" | "webp" | "dng" => return Some(Format::Photos),
        _ => {}
    }
    if crate::geo_fgb::looks_like(bytes) {
        return Some(Format::FlatGeobuf);
    }
    if bytes.starts_with(b"PK\x03\x04") {
        // A transit feed has stops.txt; any other ZIP is a zipped Shapefile or a bundle of map files.
        let feed = crate::media::zip::Zip::open(std::sync::Arc::new(bytes.to_vec())).is_ok_and(|z| crate::geo_gtfs::is_feed(&z.file_names()));
        return Some(if feed { Format::Gtfs } else { Format::Shapefile });
    }
    if trimmed.starts_with('<') {
        let low = trimmed.to_lowercase();
        return if low.contains("<kml") {
            Some(Format::Kml)
        } else if low.contains("<gpx") {
            Some(Format::Gpx)
        } else if low.contains("<trainingcenterdatabase") {
            Some(Format::Tcx)
        } else if low.contains("<osm") {
            Some(Format::Osm)
        } else {
            None
        };
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        let topo = trimmed.contains("\"Topology\"");
        let one_line = trimmed.lines().take(2).count() > 1 && trimmed.lines().filter(|l| l.trim_start().starts_with('{')).count() > 1 && !trimmed.contains("FeatureCollection");
        return Some(if topo {
            Format::TopoJson
        } else if one_line || e == "geojsonl" {
            Format::GeoJsonL
        } else {
            Format::GeoJson
        });
    }
    let first = trimmed.lines().next().unwrap_or("");
    if crate::geo_wkt::looks_like(first) {
        return Some(Format::Wkt);
    }
    if e == "json" || e == "topojson" || e == "geojson" {
        return Some(if trimmed.contains("\"Topology\"") { Format::TopoJson } else { Format::GeoJson });
    }
    if first.contains(',') || first.contains(';') || first.contains('\t') {
        return Some(Format::Csv);
    }
    let chars_ok = !first.is_empty() && first.bytes().all(|c| (63..=126).contains(&c));
    chars_ok.then_some(Format::Polyline)
}

/// Options an import can be given.
#[derive(Clone, Debug, Default)]
pub struct Options {
    pub columns: Columns,
    /// Polyline precision (5 or 6); None to work it out.
    pub precision: Option<u32>,
}

fn utf8(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// One file's features, by its format.
pub fn import_one(format: Format, name: &str, bytes: &[u8], opt: &Options) -> Result<Imported, String> {
    match format {
        Format::GeoJson => read_geojson(&utf8(bytes)).map(Imported::of),
        Format::GeoJsonL => read_jsonl(&utf8(bytes)),
        Format::Csv => read_csv(&utf8(bytes), &opt.columns),
        Format::Xlsx => read_workbook(bytes.to_vec(), &opt.columns),
        Format::Wkt => crate::geo_wkt::read(&utf8(bytes), bytes),
        Format::Polyline => read_polylines(&utf8(bytes), opt.precision),
        Format::TopoJson => crate::geo_topo::read(&utf8(bytes)),
        Format::Kml => crate::geo_xml::read_kml(&utf8(bytes)),
        Format::Kmz => crate::geo_xml::read_kmz(bytes),
        Format::Gpx => crate::geo_xml::read_gpx(&utf8(bytes)),
        Format::Tcx => crate::geo_xml::read_tcx(&utf8(bytes)),
        Format::Osm => crate::geo_xml::read_osm(&utf8(bytes)),
        Format::Shapefile => crate::geo_shp::read_zip_or_shp(name, bytes),
        Format::Photos => crate::geo_photos::read(&[(name.to_string(), bytes.to_vec())]),
        Format::FlatGeobuf => crate::geo_fgb::read(bytes),
        Format::Gtfs => crate::geo_gtfs::read(bytes),
        Format::GeoTiff => {
            let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
            let raster = crate::geo_tiff::read(base.rsplit_once('.').map_or(base, |(s, _)| s), bytes)?;
            Ok(Imported { notes: vec![tr("A picture with a place: it is laid on the map, not added to the file's text.").to_string()], rasters: vec![raster], ..Default::default() })
        }
    }
}

/// Features from some files. Shapefile parts (.shp .dbf .prj .cpg) with the same name are one; a ZIP is opened;
/// pictures are read for their locations; everything else by its format. Notes say which file each came from.
pub fn import_files(files: Vec<(String, Vec<u8>)>, opt: &Options) -> Result<Imported, String> {
    let mut out = Imported::default();
    let mut errors = Vec::new();
    let mut photos: Vec<(String, Vec<u8>)> = Vec::new();
    let mut shp_parts: Vec<(String, Vec<u8>)> = Vec::new();
    let many = files.len() > 1;
    let base = |n: &str| n.rsplit(['/', '\\']).next().unwrap_or(n).to_string();
    for (name, bytes) in files {
        let e = ext_of(&name);
        if matches!(e.as_str(), "dbf" | "prj" | "cpg" | "shx") {
            shp_parts.push((name, bytes));
            continue;
        }
        if e == "shp" {
            shp_parts.push((name, bytes));
            continue;
        }
        let Some(format) = sniff(&name, &bytes) else {
            errors.push(tf!("{} isn't a kind of map file that is known.", base(&name)));
            continue;
        };
        if format == Format::Photos {
            photos.push((name, bytes));
            continue;
        }
        match import_one(format, &name, &bytes, opt) {
            Ok(mut got) => {
                if many {
                    let n = base(&name);
                    got.notes = got.notes.into_iter().map(|m| format!("{n}: {m}")).collect();
                }
                out.feats.extend(got.feats);
                out.notes.extend(got.notes);
                out.rasters.extend(got.rasters);
            }
            Err(e) => errors.push(format!("{}: {e}", base(&name))),
        }
    }
    if !shp_parts.is_empty() {
        match crate::geo_shp::read_parts(&shp_parts) {
            Ok(got) => {
                out.feats.extend(got.feats);
                out.notes.extend(got.notes);
            }
            Err(e) => errors.push(e),
        }
    }
    if !photos.is_empty() {
        match crate::geo_photos::read(&photos) {
            Ok(got) => {
                out.feats.extend(got.feats);
                out.notes.extend(got.notes);
            }
            Err(e) => errors.push(e),
        }
    }
    if out.feats.is_empty() && out.rasters.is_empty() {
        return Err(if errors.is_empty() { tr("Nothing that can be shown on a map was found.").to_string() } else { errors.join("\n") });
    }
    out.notes.extend(errors);
    Ok(out)
}

/// What an export made: the file's bytes, and what was left out or changed.
pub struct Exported {
    pub bytes: Vec<u8>,
    pub notes: Vec<String>,
}

pub fn export(format: Format, feats: &[Feat], stem: &str) -> Result<Exported, String> {
    let text = |(s, notes): (String, Vec<String>)| Exported { bytes: s.into_bytes(), notes };
    Ok(match format {
        Format::GeoJson => Exported { bytes: collection_text(feats).into_bytes(), notes: Vec::new() },
        Format::GeoJsonL => Exported { bytes: write_jsonl(feats).into_bytes(), notes: Vec::new() },
        Format::Kml => text(crate::geo_xml::write_kml(feats, stem)),
        Format::Kmz => Exported { bytes: crate::geo_xml::write_kmz(feats, stem), notes: Vec::new() },
        Format::Gpx => text(crate::geo_xml::write_gpx(feats, stem)),
        Format::Csv => text(write_csv(feats)),
        Format::Wkt => text(crate::geo_wkt::write_all(feats)),
        Format::TopoJson => Exported { bytes: crate::geo_topo::write(feats).into_bytes(), notes: Vec::new() },
        Format::Polyline => text(write_polylines(feats, 5)),
        Format::Shapefile => {
            let (bytes, notes) = crate::geo_shp::write_zip(feats, stem)?;
            Exported { bytes, notes }
        }
        _ => return Err(tr("That format can't be written.").to_string()),
    })
}

/// Pasted text: a coordinate string or box (as `geo_coords` reads), WKT, an encoded polyline or GeoJSON.
pub fn from_pasted(text: &str) -> Option<Imported> {
    let t = text.trim();
    // GeoJSON copied from a file with notes in it starts with a comment.
    let uncommented;
    let t = if t.starts_with("//") || t.starts_with("/*") {
        uncommented = strip_json_comments(t).trim().to_string();
        uncommented.as_str()
    } else {
        t
    };
    if t.is_empty() {
        return None;
    }
    if t.starts_with('{') {
        return read_geojson(t).ok().map(Imported::of);
    }
    if let Some(found) = crate::geo_coords::parse(t) {
        return Some(Imported::of(vec![match found {
            crate::geo_coords::Found::Point(p) => Feat::new(G::Point(P::new(p[0], p[1]))),
            crate::geo_coords::Found::Box([w, s, e, n]) => Feat::new(G::Polygon(vec![vec![P::new(w, s), P::new(e, s), P::new(e, n), P::new(w, n), P::new(w, s)]])).with("name", tr("Box")),
        }]));
    }
    if t.starts_with('{') || t.starts_with('[') {
        return read_geojson(t).ok().map(Imported::of);
    }
    if crate::geo_wkt::looks_like(t) {
        return crate::geo_wkt::read(t, t.as_bytes()).ok();
    }
    let lines: Vec<&str> = t.lines().collect();
    // Several places, one to a line.
    if lines.len() > 1 {
        let feats: Vec<Feat> = lines
            .iter()
            .filter_map(|l| match crate::geo_coords::parse(l) {
                Some(crate::geo_coords::Found::Point(p)) => Some(Feat::new(G::Point(P::new(p[0], p[1])))),
                _ => None,
            })
            .collect();
        if feats.len() == lines.len() {
            return Some(Imported::of(feats));
        }
    }
    if t.bytes().all(|c| (63..=126).contains(&c)) && t.len() >= 6 {
        return read_polylines(t, None).ok();
    }
    None
}

#[cfg(test)]
#[path = "geo_formats_tests.rs"]
mod tests;
