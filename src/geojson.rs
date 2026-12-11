//! Reading GeoJSON (RFC 7946) for the map preview. No window here (see `geo_host` and `geo_view`).
//!
//! Positions are (longitude, latitude), a third value being ignored. Every feature keeps its place in the text,
//! so that a click on the map can put the caret there and the caret can pick the feature out. A part that can't be
//! read is reported with its line, and the rest is still read.

use crate::i18n::{tf, tr};

/// A longitude and latitude, in degrees.
pub type Pos = [f64; 2];

/// A stretch of the text. `bytes` are offsets into the text as the host joins it (the lines with "\n" between, each
/// as `readable_text` gives it); `start` and `end` are (line, column in characters), from 0, `end` just after the last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub bytes: std::ops::Range<usize>,
    pub start: (usize, usize),
    pub end: (usize, usize),
}

/// What a feature is drawn as. Multi-parts and geometry collections are flattened into these.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Point(Pos),
    Line(Vec<Pos>),
    /// The outer ring, then the holes. Each ring is closed.
    Polygon(Vec<Vec<Pos>>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkerSize {
    Small,
    Medium,
    Large,
}

/// The simplestyle-spec properties (github.com/mapbox/simplestyle-spec) that were present.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Style {
    pub marker_color: Option<[u8; 3]>,
    pub marker_size: Option<MarkerSize>,
    pub stroke: Option<[u8; 3]>,
    pub stroke_width: Option<f32>,
    pub stroke_opacity: Option<f32>,
    pub fill: Option<[u8; 3]>,
    pub fill_opacity: Option<f32>,
}

#[derive(Clone, Debug)]
pub struct Feature {
    /// "Point", "Polygon", "MultiPolygon", ... as the file says (or "Feature" with no geometry).
    pub kind: String,
    pub shapes: Vec<Shape>,
    /// Each property and its value, as text (nested values as compact JSON).
    pub props: Vec<(String, String)>,
    pub style: Style,
    /// (longitude, latitude) lowest then highest; None with no positions.
    pub bbox: Option<[f64; 4]>,
    /// Where it is in the text: (line, column in characters), from 0, to just after its last character.
    pub start: (usize, usize),
    pub end: (usize, usize),
    /// The same place, with its byte offsets as well (see `Span`).
    #[allow(dead_code, reason = "public for the editing layer to be built on this viewer (see NOTES.md)")]
    pub span: Span,
    /// The feature's `geometry` object (for a bare geometry, the whole thing); None if it has none or null.
    #[allow(dead_code, reason = "public for the editing layer to be built on this viewer (see NOTES.md)")]
    pub geometry_span: Option<Span>,
    /// For each of `shapes`, where its coordinates are written: the array of a Point, LineString or Polygon, or
    /// the one item of a Multi* geometry. The same length as `shapes`.
    #[allow(dead_code, reason = "public for the editing layer to be built on this viewer (see NOTES.md)")]
    pub shape_spans: Vec<Span>,
}

impl Feature {
    /// A name to show: the `name` or `title` property, else the kind.
    pub fn label(&self) -> String {
        for key in ["name", "title"] {
            if let Some((_, value)) = self.props.iter().find(|(k, _)| k == key)
                && !value.is_empty()
            {
                return value.clone();
            }
        }
        self.kind.clone()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// From 0.
    pub line: usize,
    pub message: String,
}

#[derive(Clone, Debug, Default)]
pub struct Geo {
    pub features: Vec<Feature>,
    pub bbox: Option<[f64; 4]>,
    pub problems: Vec<Problem>,
    pub points: usize,
}

impl Geo {
    /// The feature whose text holds this place in the text: (line, column), both from 0.
    pub fn feature_at(&self, line: usize, col: usize) -> Option<usize> {
        self.features.iter().position(|f| f.start <= (line, col) && (line, col) <= f.end)
    }

    /// The feature whose text holds this line (the first, if two share it).
    #[cfg(test)]
    pub fn feature_at_line(&self, line: usize) -> Option<usize> {
        self.features.iter().position(|f| f.start.0 <= line && line <= f.end.0)
    }
}

// ---------- A JSON reader that remembers where things are ----------

#[derive(Debug)]
enum V {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<N>),
    Obj(Vec<(String, N)>),
}

#[derive(Debug)]
struct N {
    v: V,
    start: usize,
    end: usize,
}

const MOST_DEPTH: usize = 100;

struct Reader<'a> {
    src: &'a [u8],
    at: usize,
    problems: Vec<(usize, String)>,
}

impl Reader<'_> {
    /// Skips what a comment is at `at` (`// ...` to the end of the line, `/* ... */`); the place after it, if there is one.
    fn comment_end(&self, at: usize) -> Option<usize> {
        match (self.src.get(at), self.src.get(at + 1)) {
            (Some(b'/'), Some(b'/')) => Some(self.src[at..].iter().position(|c| *c == b'\n').map_or(self.src.len(), |n| at + n)),
            (Some(b'/'), Some(b'*')) => Some(self.src[at + 2..].windows(2).position(|w| w == b"*/").map_or(self.src.len(), |n| at + 2 + n + 2)),
            _ => None,
        }
    }

    /// Spaces and comments. GeoJSON files written by hand often have `//` notes in them; they're read past, and the
    /// editing keeps them (see `geo_edit`).
    fn blank(&mut self) {
        loop {
            while self.at < self.src.len() && matches!(self.src[self.at], b' ' | b'\t' | b'\n' | b'\r') {
                self.at += 1;
            }
            match self.comment_end(self.at) {
                Some(end) => self.at = end,
                None => break,
            }
        }
        // A byte order mark.
        if self.at == 0 && self.src.starts_with(&[0xEF, 0xBB, 0xBF]) {
            self.at = 3;
            self.blank();
        }
    }

    fn fail<T>(&self, at: usize, message: String) -> Result<T, (usize, String)> {
        Err((at, message))
    }

    fn value(&mut self, depth: usize) -> Result<N, (usize, String)> {
        self.blank();
        let start = self.at;
        let Some(&c) = self.src.get(self.at) else { return self.fail(start, tr("The file ends where a value should be").into()) };
        if depth > MOST_DEPTH {
            return self.fail(start, tr("Too deeply nested").into());
        }
        let v = match c {
            b'{' => self.object(depth)?,
            b'[' => self.array(depth)?,
            b'"' => V::Str(self.string()?),
            b't' | b'f' | b'n' => {
                let word: &[u8] = if self.src[self.at..].starts_with(b"true") {
                    b"true"
                } else if self.src[self.at..].starts_with(b"false") {
                    b"false"
                } else if self.src[self.at..].starts_with(b"null") {
                    b"null"
                } else {
                    return self.fail(start, tr("Not a JSON value").into());
                };
                self.at += word.len();
                match word[0] {
                    b't' => V::Bool(true),
                    b'f' => V::Bool(false),
                    _ => V::Null,
                }
            }
            b'-' | b'0'..=b'9' => {
                let from = self.at;
                while self.at < self.src.len() && matches!(self.src[self.at], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                    self.at += 1;
                }
                match std::str::from_utf8(&self.src[from..self.at]).ok().and_then(|t| t.parse::<f64>().ok()) {
                    Some(n) => V::Num(n),
                    None => return self.fail(start, tr("Not a number").into()),
                }
            }
            _ => return self.fail(start, tr("Not a JSON value").into()),
        };
        Ok(N { v, start, end: self.at })
    }

    fn string(&mut self) -> Result<String, (usize, String)> {
        let start = self.at;
        self.at += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let Some(&c) = self.src.get(self.at) else { return self.fail(start, tr("A string is never closed").into()) };
            self.at += 1;
            match c {
                b'"' => return Ok(String::from_utf8_lossy(&out).into_owned()),
                b'\\' => {
                    let Some(&e) = self.src.get(self.at) else { return self.fail(start, tr("A string is never closed").into()) };
                    self.at += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'u' => {
                            let hex = |s: &[u8]| std::str::from_utf8(s).ok().and_then(|t| u32::from_str_radix(t, 16).ok());
                            let Some(mut code) = self.src.get(self.at..self.at + 4).and_then(hex) else { return self.fail(self.at, tr("A bad \\u escape").into()) };
                            self.at += 4;
                            if (0xD800..0xDC00).contains(&code)
                                && self.src.get(self.at..self.at + 2) == Some(b"\\u")
                                && let Some(low) = self.src.get(self.at + 2..self.at + 6).and_then(hex).filter(|l| (0xDC00..0xE000).contains(l))
                            {
                                code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                                self.at += 6;
                            }
                            let ch = char::from_u32(code).unwrap_or('\u{FFFD}');
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                        other => out.push(other),
                    }
                }
                _ => out.push(c),
            }
        }
    }

    fn object(&mut self, depth: usize) -> Result<V, (usize, String)> {
        let open = self.at;
        self.at += 1;
        let mut members = Vec::new();
        loop {
            self.blank();
            match self.src.get(self.at) {
                Some(b'}') => {
                    self.at += 1;
                    return Ok(V::Obj(members));
                }
                Some(b'"') => {}
                Some(_) => return self.fail(self.at, tr("A name in quotes was expected").into()),
                None => return self.fail(open, tr("An object is never closed").into()),
            }
            let key = self.string()?;
            self.blank();
            if self.src.get(self.at) != Some(&b':') {
                return self.fail(self.at, tr("A colon was expected").into());
            }
            self.at += 1;
            let value = self.value(depth + 1)?;
            members.push((key, value));
            self.blank();
            match self.src.get(self.at) {
                Some(b',') => self.at += 1,
                Some(b'}') => {}
                Some(_) => return self.fail(self.at, tr("A comma or } was expected").into()),
                None => return self.fail(open, tr("An object is never closed").into()),
            }
        }
    }

    /// Skips to the comma or closing bracket that ends the element starting at `from`, so a bad element costs only itself.
    fn skip_element(&mut self, from: usize) -> bool {
        let (mut depth, mut i) = (0usize, from);
        while i < self.src.len() {
            match self.src[i] {
                b'"' => {
                    i += 1;
                    while i < self.src.len() && self.src[i] != b'"' {
                        if self.src[i] == b'\\' {
                            i += 1;
                        }
                        i += 1;
                    }
                }
                b'/' if self.comment_end(i).is_some() => {
                    i = self.comment_end(i).unwrap_or(i).saturating_sub(1);
                }
                b'[' | b'{' => depth += 1,
                b']' | b'}' if depth == 0 => {
                    self.at = i;
                    return true;
                }
                b']' | b'}' => depth -= 1,
                b',' if depth == 0 => {
                    self.at = i;
                    return true;
                }
                _ => {}
            }
            i += 1;
        }
        false
    }

    fn array(&mut self, depth: usize) -> Result<V, (usize, String)> {
        let open = self.at;
        self.at += 1;
        let mut items = Vec::new();
        loop {
            self.blank();
            match self.src.get(self.at) {
                Some(b']') => {
                    self.at += 1;
                    return Ok(V::Arr(items));
                }
                None => return self.fail(open, tr("An array is never closed").into()),
                _ => {}
            }
            let from = self.at;
            match self.value(depth + 1) {
                Ok(item) => items.push(item),
                Err(problem) => {
                    self.problems.push(problem);
                    if !self.skip_element(from) {
                        return self.fail(open, tr("An array is never closed").into());
                    }
                }
            }
            self.blank();
            match self.src.get(self.at) {
                Some(b',') => self.at += 1,
                Some(b']') => {}
                Some(_) => return self.fail(self.at, tr("A comma or ] was expected").into()),
                None => return self.fail(open, tr("An array is never closed").into()),
            }
        }
    }
}

// ---------- From the reader's tree to features ----------

struct Lines {
    starts: Vec<usize>,
}

impl Lines {
    fn new(src: &str) -> Self {
        let mut starts = vec![0];
        starts.extend(src.bytes().enumerate().filter(|(_, b)| *b == b'\n').map(|(i, _)| i + 1));
        Lines { starts }
    }

    fn line(&self, byte: usize) -> usize {
        self.starts.partition_point(|s| *s <= byte) - 1
    }

    fn place(&self, src: &str, byte: usize) -> (usize, usize) {
        let line = self.line(byte);
        let from = self.starts[line];
        (line, src.get(from..byte).map_or(0, |t| t.chars().count()))
    }
}

struct Build<'a> {
    shape_spans: Vec<Span>,
    src: &'a str,
    lines: Lines,
    problems: Vec<Problem>,
    points: usize,
}

const GEOMETRIES: [&str; 7] = ["Point", "MultiPoint", "LineString", "MultiLineString", "Polygon", "MultiPolygon", "GeometryCollection"];

fn member<'a>(members: &'a [(String, N)], key: &str) -> Option<&'a N> {
    members.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn type_of(members: &[(String, N)]) -> Option<&str> {
    match member(members, "type") {
        Some(N { v: V::Str(s), .. }) => Some(s),
        _ => None,
    }
}

/// What File, New as, Data, GeoJSON (a map) starts with: an empty collection, shown as the world map, to add features to.
pub const STARTER: &str = "{\n  \"type\": \"FeatureCollection\",\n  \"features\": []\n}\n";

#[cfg(test)]
#[test]
fn the_new_as_starter_is_an_empty_feature_collection() {
    assert!(crate::json_edit::is_geojson(STARTER));
    assert!(parse(STARTER).features.is_empty());
}

impl Build<'_> {
    fn span(&self, n: &N) -> Span {
        Span { bytes: n.start..n.end, start: self.lines.place(self.src, n.start), end: self.lines.place(self.src, n.end) }
    }

    fn add_many(&mut self, shapes: &mut Vec<Shape>, found: Vec<(Shape, Span)>) {
        for (shape, span) in found {
            shapes.push(shape);
            self.shape_spans.push(span);
        }
    }

    fn problem(&mut self, at: usize, message: String) {
        let line = self.lines.line(at);
        self.problems.push(Problem { line, message });
    }

    fn pos(&mut self, n: &N) -> Option<Pos> {
        let V::Arr(items) = &n.v else {
            self.problem(n.start, tr("A position should be a list of numbers").into());
            return None;
        };
        let (Some(N { v: V::Num(lon), .. }), Some(N { v: V::Num(lat), .. })) = (items.first(), items.get(1)) else {
            self.problem(n.start, tr("A position needs a longitude and a latitude").into());
            return None;
        };
        if !lon.is_finite() || !lat.is_finite() || lat.abs() > 90.0 || lon.abs() > 540.0 {
            let (lon, lat) = (*lon, *lat);
            self.problem(n.start, tf!("The position {lon}, {lat} is off the Earth"));
            return None;
        }
        self.points += 1;
        Some([*lon, *lat])
    }

    fn line(&mut self, n: &N) -> Option<Vec<Pos>> {
        let V::Arr(items) = &n.v else {
            self.problem(n.start, tr("A line should be a list of positions").into());
            return None;
        };
        let out: Vec<Pos> = items.iter().filter_map(|p| self.pos(p)).collect();
        if out.len() < 2 {
            self.problem(n.start, tr("A line needs at least two positions").into());
            return None;
        }
        Some(out)
    }

    fn polygon(&mut self, n: &N) -> Option<Vec<Vec<Pos>>> {
        let V::Arr(rings) = &n.v else {
            self.problem(n.start, tr("A polygon should be a list of rings").into());
            return None;
        };
        let mut out = Vec::new();
        for ring in rings {
            let Some(mut r) = self.ring(ring) else { continue };
            if r.first() != r.last() {
                r.push(r[0]);
            }
            if r.len() < 4 {
                self.problem(ring.start, tr("A ring needs at least three positions").into());
                continue;
            }
            out.push(r);
        }
        if out.is_empty() { None } else { Some(out) }
    }

    fn ring(&mut self, n: &N) -> Option<Vec<Pos>> {
        let V::Arr(items) = &n.v else {
            self.problem(n.start, tr("A ring should be a list of positions").into());
            return None;
        };
        Some(items.iter().filter_map(|p| self.pos(p)).collect())
    }

    /// A geometry's shapes. Its kind is pushed onto `kinds`.
    fn geometry(&mut self, n: &N, shapes: &mut Vec<Shape>, kind: &mut String, depth: usize) {
        let V::Obj(members) = &n.v else {
            if !matches!(n.v, V::Null) {
                self.problem(n.start, tr("A geometry should be an object").into());
            }
            return;
        };
        let Some(t) = type_of(members) else {
            self.problem(n.start, tr("A geometry has no type").into());
            return;
        };
        if kind.is_empty() {
            *kind = t.to_string();
        }
        if t == "GeometryCollection" {
            let Some(N { v: V::Arr(items), .. }) = member(members, "geometries") else {
                self.problem(n.start, tr("A GeometryCollection has no geometries list").into());
                return;
            };
            if depth > 8 {
                self.problem(n.start, tr("Geometry collections nested too deeply").into());
                return;
            }
            for item in items {
                self.geometry(item, shapes, kind, depth + 1);
            }
            return;
        }
        let Some(coords) = member(members, "coordinates") else {
            if GEOMETRIES.contains(&t) {
                self.problem(n.start, tf!("The {t} has no coordinates"));
            } else {
                self.problem(n.start, tf!("{t} isn't a geometry type"));
            }
            return;
        };
        let many = |this: &mut Self, f: fn(&mut Self, &N) -> Option<Shape>| -> Vec<(Shape, Span)> {
            match &coords.v {
                V::Arr(items) => items.iter().filter_map(|i| f(this, i).map(|s| (s, this.span(i)))).collect(),
                _ => {
                    this.problem(coords.start, tr("The coordinates should be a list").into());
                    Vec::new()
                }
            }
        };
        match t {
            "Point" => {
                if let Some(p) = self.pos(coords) {
                    shapes.push(Shape::Point(p));
                    self.shape_spans.push(self.span(coords));
                }
            }
            "MultiPoint" => {
                let found = many(self, |this, n| this.pos(n).map(Shape::Point));
                self.add_many(shapes, found);
            }
            "LineString" => {
                if let Some(l) = self.line(coords) {
                    shapes.push(Shape::Line(l));
                    self.shape_spans.push(self.span(coords));
                }
            }
            "MultiLineString" => {
                let found = many(self, |this, n| this.line(n).map(Shape::Line));
                self.add_many(shapes, found);
            }
            "Polygon" => {
                if let Some(p) = self.polygon(coords) {
                    shapes.push(Shape::Polygon(p));
                    self.shape_spans.push(self.span(coords));
                }
            }
            "MultiPolygon" => {
                let found = many(self, |this, n| this.polygon(n).map(Shape::Polygon));
                self.add_many(shapes, found);
            }
            _ => self.problem(n.start, tf!("{t} isn't a geometry type")),
        }
    }

    fn feature(&mut self, n: &N, geometry: Option<&N>, props: Option<&N>, kind_hint: &str) -> Feature {
        let mut shapes = Vec::new();
        let mut kind = String::new();
        self.shape_spans.clear();
        if let Some(g) = geometry {
            self.geometry(g, &mut shapes, &mut kind, 0);
        }
        let shape_spans = std::mem::take(&mut self.shape_spans);
        let geometry_span = geometry.filter(|g| matches!(g.v, V::Obj(_))).map(|g| self.span(g));
        if kind.is_empty() {
            kind = kind_hint.to_string();
        }
        let mut bbox: Option<[f64; 4]> = None;
        for s in &shapes {
            let mut add = |p: &Pos| {
                let b = bbox.get_or_insert([p[0], p[1], p[0], p[1]]);
                b[0] = b[0].min(p[0]);
                b[1] = b[1].min(p[1]);
                b[2] = b[2].max(p[0]);
                b[3] = b[3].max(p[1]);
            };
            match s {
                Shape::Point(p) => add(p),
                Shape::Line(l) => l.iter().for_each(&mut add),
                Shape::Polygon(rings) => rings.iter().flatten().for_each(&mut add),
            }
        }
        let mut list = Vec::new();
        if let Some(N { v: V::Obj(members), .. }) = props {
            for (k, v) in members {
                list.push((k.clone(), self.show(v)));
            }
        }
        let style = style_of(&list);
        Feature { kind, shapes, props: list, style, bbox, start: self.lines.place(self.src, n.start), end: self.lines.place(self.src, n.end), span: self.span(n), geometry_span, shape_spans }
    }

    fn show(&self, n: &N) -> String {
        match &n.v {
            V::Str(s) => s.clone(),
            V::Num(x) => {
                if x.fract() == 0.0 && x.abs() < 1e15 { format!("{}", *x as i64) } else { format!("{x}") }
            }
            V::Bool(b) => b.to_string(),
            V::Null => "null".into(),
            _ => {
                let text: String = self.src.get(n.start..n.end).unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
                if text.chars().count() > 200 { format!("{}\u{2026}", text.chars().take(200).collect::<String>()) } else { text }
            }
        }
    }

    fn feature_node(&mut self, n: &N, out: &mut Vec<Feature>) {
        let V::Obj(members) = &n.v else {
            self.problem(n.start, tr("A feature should be an object").into());
            return;
        };
        match type_of(members) {
            Some("Feature") => {
                let f = self.feature(n, member(members, "geometry"), member(members, "properties"), "Feature");
                out.push(f);
            }
            Some(t) if GEOMETRIES.contains(&t) => {
                let f = self.feature(n, Some(n), None, t);
                out.push(f);
            }
            Some(t) => self.problem(n.start, tf!("{t} isn't a feature")),
            None => self.problem(n.start, tr("A feature has no type").into()),
        }
    }
}

fn colour(text: &str) -> Option<[u8; 3]> {
    let t = text.trim();
    let hex = t.strip_prefix('#').unwrap_or(t);
    let c = match hex.len() {
        3 => {
            let v: Vec<u8> = hex.chars().filter_map(|c| c.to_digit(16).map(|d| (d * 17) as u8)).collect();
            if v.len() != 3 {
                return None;
            }
            [v[0], v[1], v[2]]
        }
        6 => {
            let b = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
            [b(0)?, b(2)?, b(4)?]
        }
        _ => return None,
    };
    Some(c)
}

fn style_of(props: &[(String, String)]) -> Style {
    let get = |key: &str| props.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
    let number = |key: &str, max: f32| get(key).and_then(|v| v.trim().parse::<f32>().ok()).filter(|x| x.is_finite() && *x >= 0.0).map(|x| x.min(max));
    Style {
        marker_color: get("marker-color").and_then(colour),
        marker_size: get("marker-size").and_then(|s| match s.trim() {
            "small" => Some(MarkerSize::Small),
            "medium" => Some(MarkerSize::Medium),
            "large" => Some(MarkerSize::Large),
            _ => None,
        }),
        stroke: get("stroke").and_then(colour),
        stroke_width: number("stroke-width", 50.0),
        stroke_opacity: number("stroke-opacity", 1.0),
        fill: get("fill").and_then(colour),
        fill_opacity: number("fill-opacity", 1.0),
    }
}

/// Reads GeoJSON text. Whatever can't be read is listed in `problems`; the rest is returned.
pub fn parse(src: &str) -> Geo {
    let lines = Lines::new(src);
    let mut reader = Reader { src: src.as_bytes(), at: 0, problems: Vec::new() };
    let root = reader.value(0);
    let trailing = {
        reader.blank();
        reader.at < src.len()
    };
    let mut build = Build { shape_spans: Vec::new(), src, lines, problems: Vec::new(), points: 0 };
    for (at, message) in std::mem::take(&mut reader.problems) {
        build.problem(at, message);
    }
    let mut features = Vec::new();
    match root {
        Err((at, message)) => build.problem(at, message),
        Ok(root) => {
            if trailing {
                build.problem(reader.at, tr("There is text after the end of the GeoJSON").into());
            }
            match &root.v {
                V::Obj(members) => match type_of(members) {
                    Some("FeatureCollection") => match member(members, "features") {
                        Some(N { v: V::Arr(items), .. }) => {
                            for item in items {
                                build.feature_node(item, &mut features);
                            }
                        }
                        _ => build.problem(root.start, tr("A FeatureCollection has no features list").into()),
                    },
                    Some(_) => build.feature_node(&root, &mut features),
                    None => build.problem(root.start, tr("This isn't GeoJSON: it has no type").into()),
                },
                _ => build.problem(root.start, tr("This isn't GeoJSON: it should be an object").into()),
            }
        }
    }
    let mut bbox: Option<[f64; 4]> = None;
    for f in &features {
        if let Some(b) = f.bbox {
            let t = bbox.get_or_insert(b);
            t[0] = t[0].min(b[0]);
            t[1] = t[1].min(b[1]);
            t[2] = t[2].max(b[2]);
            t[3] = t[3].max(b[3]);
        }
    }
    let mut problems = build.problems;
    problems.sort_by_key(|p| p.line);
    Geo { features, bbox, problems, points: build.points }
}

#[cfg(test)]
#[path = "geojson_tests.rs"]
mod tests;
