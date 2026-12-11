//! FlatGeobuf (`.fgb`) read from the format's published specification (flatgeobuf.org): the file is the magic bytes,
//! a size and a FlatBuffers header, an optional packed R-tree index (skipped over), then each feature as a size and a
//! FlatBuffers table. FlatBuffers is read here by hand (tables with a vtable of field offsets, vectors with a length
//! in front). No window here.

use crate::geo_formats::{Feat, G, Imported, P};
use crate::i18n::{tf, tr};
use serde_json::{Map, Number, Value};

const MAGIC: [u8; 8] = [0x66, 0x67, 0x62, 0x03, 0x66, 0x67, 0x62, 0x00];

/// Whether bytes start as a FlatGeobuf file does (any version of the format's third generation).
pub fn looks_like(bytes: &[u8]) -> bool {
    bytes.len() >= 8 && bytes[..3] == MAGIC[..3] && bytes[4..7] == MAGIC[4..7]
}

/// A FlatBuffers buffer being read.
struct Buf<'a>(&'a [u8]);

/// A table: the buffer and where the table starts.
#[derive(Clone, Copy)]
struct Table<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Buf<'a> {
    fn u32(&self, at: usize) -> Option<u32> {
        self.0.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    fn root(&self) -> Option<Table<'a>> {
        let at = self.u32(0)? as usize;
        (at + 4 <= self.0.len()).then_some(Table { b: self.0, at })
    }
}

fn le_u16(b: &[u8], at: usize) -> Option<u16> {
    b.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
}

fn le_u32(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn le_u64(b: &[u8], at: usize) -> Option<u64> {
    b.get(at..at + 8).map(|s| u64::from_le_bytes(s.try_into().unwrap_or([0; 8])))
}

impl<'a> Table<'a> {
    /// Where field number `i` is stored, or None if it was left out (so it has its default).
    fn field(&self, i: usize) -> Option<usize> {
        let soffset = le_u32(self.b, self.at)? as i32;
        let vtable = (self.at as i64 - i64::from(soffset)) as usize;
        let size = usize::from(le_u16(self.b, vtable)?);
        let slot = 4 + 2 * i;
        if slot + 2 > size {
            return None;
        }
        match le_u16(self.b, vtable + slot)? {
            0 => None,
            off => Some(self.at + usize::from(off)),
        }
    }

    fn u8(&self, i: usize, default: u8) -> u8 {
        self.field(i).and_then(|p| self.b.get(p).copied()).unwrap_or(default)
    }

    fn i32(&self, i: usize, default: i32) -> i32 {
        self.field(i).and_then(|p| le_u32(self.b, p)).map_or(default, |v| v as i32)
    }

    fn u16(&self, i: usize, default: u16) -> u16 {
        self.field(i).and_then(|p| le_u16(self.b, p)).unwrap_or(default)
    }

    fn u64(&self, i: usize, default: u64) -> u64 {
        self.field(i).and_then(|p| le_u64(self.b, p)).unwrap_or(default)
    }

    /// The place a reference stored at field `i` points to.
    fn follow(&self, i: usize) -> Option<usize> {
        let p = self.field(i)?;
        Some(p + le_u32(self.b, p)? as usize)
    }

    fn table(&self, i: usize) -> Option<Table<'a>> {
        let at = self.follow(i)?;
        (at + 4 <= self.b.len()).then_some(Table { b: self.b, at })
    }

    fn string(&self, i: usize) -> Option<String> {
        let at = self.follow(i)?;
        let len = le_u32(self.b, at)? as usize;
        self.b.get(at + 4..at + 4 + len).map(|s| String::from_utf8_lossy(s).into_owned())
    }

    /// A vector's start (after its length) and length.
    fn vector(&self, i: usize) -> Option<(usize, usize)> {
        let at = self.follow(i)?;
        let len = le_u32(self.b, at)? as usize;
        Some((at + 4, len))
    }

    fn doubles(&self, i: usize) -> Vec<f64> {
        let Some((start, len)) = self.vector(i) else { return Vec::new() };
        (0..len).filter_map(|k| le_u64(self.b, start + 8 * k).map(f64::from_bits)).collect()
    }

    fn uints(&self, i: usize) -> Vec<u32> {
        let Some((start, len)) = self.vector(i) else { return Vec::new() };
        (0..len).filter_map(|k| le_u32(self.b, start + 4 * k)).collect()
    }

    fn tables(&self, i: usize) -> Vec<Table<'a>> {
        let Some((start, len)) = self.vector(i) else { return Vec::new() };
        (0..len)
            .filter_map(|k| {
                let p = start + 4 * k;
                let at = p + le_u32(self.b, p)? as usize;
                (at + 4 <= self.b.len()).then_some(Table { b: self.b, at })
            })
            .collect()
    }

    fn bytes(&self, i: usize) -> &'a [u8] {
        match self.vector(i) {
            Some((start, len)) => self.b.get(start..start + len).unwrap_or(&[]),
            None => &[],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Unknown,
    Point,
    Line,
    Polygon,
    MultiPoint,
    MultiLine,
    MultiPolygon,
    Collection,
}

fn kind_of(n: u8) -> Kind {
    match n {
        1 => Kind::Point,
        2 => Kind::Line,
        3 => Kind::Polygon,
        4 => Kind::MultiPoint,
        5 => Kind::MultiLine,
        6 => Kind::MultiPolygon,
        7 => Kind::Collection,
        _ => Kind::Unknown,
    }
}

struct Column {
    name: String,
    kind: u8,
}

/// What the header says that matters here.
struct Header {
    kind: Kind,
    columns: Vec<Column>,
    count: u64,
    index_node_size: u16,
    /// The EPSG code, if one is given (0 or 4326 are longitude and latitude).
    crs: i32,
}

fn read_header(t: Table) -> Header {
    Header {
        kind: kind_of(t.u8(2, 0)),
        columns: t.tables(7).into_iter().map(|c| Column { name: c.string(0).unwrap_or_default(), kind: c.u8(1, 0) }).collect(),
        count: t.u64(8, 0),
        index_node_size: t.u16(9, 16),
        crs: t.table(10).map_or(0, |c| c.i32(1, 0)),
    }
}

/// The bytes the packed R-tree index takes: 40 bytes a node, the leaves and each level above them.
fn index_size(count: u64, node_size: u16) -> u64 {
    if node_size < 2 || count == 0 {
        return 0;
    }
    let node = u64::from(node_size.clamp(2, u16::MAX));
    let (mut level, mut nodes) = (count, count);
    loop {
        level = level.div_ceil(node);
        nodes += level;
        if level <= 1 {
            break;
        }
    }
    nodes * 40
}

struct Coords {
    xy: Vec<f64>,
    z: Vec<f64>,
    ends: Vec<u32>,
}

fn coords(g: Table) -> Coords {
    Coords { xy: g.doubles(1), z: g.doubles(2), ends: g.uints(0) }
}

impl Coords {
    fn point(&self, i: usize) -> Option<P> {
        let (x, y) = (*self.xy.get(2 * i)?, *self.xy.get(2 * i + 1)?);
        Some(P::xyz(x, y, self.z.get(i).copied()))
    }

    fn points(&self, from: usize, to: usize) -> Vec<P> {
        (from..to).filter_map(|i| self.point(i)).collect()
    }

    fn count(&self) -> usize {
        self.xy.len() / 2
    }

    /// The runs the `ends` cut the coordinates into (one run if there are none).
    fn runs(&self) -> Vec<Vec<P>> {
        if self.ends.is_empty() {
            return vec![self.points(0, self.count())];
        }
        let mut from = 0;
        self.ends
            .iter()
            .map(|e| {
                let to = (*e as usize).min(self.count());
                let run = self.points(from.min(to), to);
                from = to;
                run
            })
            .collect()
    }
}

fn geometry(g: Table, inherited: Kind, depth: usize) -> Option<G> {
    if depth > 8 {
        return None;
    }
    let own = kind_of(g.u8(6, 0));
    let kind = if own == Kind::Unknown { inherited } else { own };
    let c = coords(g);
    Some(match kind {
        Kind::Point => G::Point(c.point(0)?),
        Kind::Line => G::Line(c.points(0, c.count())),
        Kind::MultiPoint => G::MultiPoint(c.points(0, c.count())),
        Kind::Polygon => G::Polygon(c.runs()),
        Kind::MultiLine => G::MultiLine(c.runs()),
        Kind::MultiPolygon => {
            let parts: Vec<Vec<Vec<P>>> = g.tables(7).into_iter().filter_map(|p| if let Some(G::Polygon(r)) = geometry(p, Kind::Polygon, depth + 1) { Some(r) } else { None }).collect();
            G::MultiPolygon(parts)
        }
        Kind::Collection => G::Collection(g.tables(7).into_iter().filter_map(|p| geometry(p, Kind::Unknown, depth + 1)).collect()),
        Kind::Unknown => return None,
    })
}

fn number(v: f64) -> Value {
    Number::from_f64(v).map_or(Value::Null, Value::Number)
}

/// The properties blob: a column number and then the value, over and over.
fn properties(columns: &[Column], mut b: &[u8]) -> Map<String, Value> {
    let mut out = Map::new();
    while b.len() >= 2 {
        let index = usize::from(u16::from_le_bytes([b[0], b[1]]));
        b = &b[2..];
        let Some(column) = columns.get(index) else { break };
        let take = |n: usize, b: &mut &[u8]| -> Option<Vec<u8>> {
            let got = b.get(..n)?.to_vec();
            *b = &b[n..];
            Some(got)
        };
        let value = match column.kind {
            0 => take(1, &mut b).map(|v| Value::from(v[0] as i8)),
            1 => take(1, &mut b).map(|v| Value::from(v[0])),
            2 => take(1, &mut b).map(|v| Value::from(v[0] != 0)),
            3 => take(2, &mut b).map(|v| Value::from(i16::from_le_bytes([v[0], v[1]]))),
            4 => take(2, &mut b).map(|v| Value::from(u16::from_le_bytes([v[0], v[1]]))),
            5 => take(4, &mut b).map(|v| Value::from(i32::from_le_bytes([v[0], v[1], v[2], v[3]]))),
            6 => take(4, &mut b).map(|v| Value::from(u32::from_le_bytes([v[0], v[1], v[2], v[3]]))),
            7 => take(8, &mut b).map(|v| Value::from(i64::from_le_bytes(v.try_into().unwrap_or([0; 8])))),
            8 => take(8, &mut b).map(|v| Value::from(u64::from_le_bytes(v.try_into().unwrap_or([0; 8])))),
            9 => take(4, &mut b).map(|v| number(f64::from(f32::from_le_bytes([v[0], v[1], v[2], v[3]])))),
            10 => take(8, &mut b).map(|v| number(f64::from_le_bytes(v.try_into().unwrap_or([0; 8])))),
            11..=14 => {
                let len = take(4, &mut b).map(|v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]) as usize);
                len.and_then(|n| take(n, &mut b)).map(|v| {
                    let text = String::from_utf8_lossy(&v).into_owned();
                    if column.kind == 12 { serde_json::from_str(&text).unwrap_or(Value::String(text)) } else if column.kind == 14 { Value::String(format!("{} bytes", v.len())) } else { Value::String(text) }
                })
            }
            _ => None,
        };
        let Some(value) = value else { break };
        out.insert(column.name.clone(), value);
    }
    out
}

/// Metres of Web Mercator as longitude and latitude, for files written in EPSG:3857.
fn from_web_mercator(g: &G) -> G {
    let conv = |p: &P| {
        let r = 6_378_137.0;
        P::xyz((p.x / r).to_degrees(), (2.0 * (p.y / r).exp().atan() - std::f64::consts::FRAC_PI_2).to_degrees(), p.z)
    };
    match g {
        G::Point(p) => G::Point(conv(p)),
        G::MultiPoint(p) => G::MultiPoint(p.iter().map(conv).collect()),
        G::Line(p) => G::Line(p.iter().map(conv).collect()),
        G::MultiLine(r) => G::MultiLine(r.iter().map(|l| l.iter().map(conv).collect()).collect()),
        G::Polygon(r) => G::Polygon(r.iter().map(|l| l.iter().map(conv).collect()).collect()),
        G::MultiPolygon(m) => G::MultiPolygon(m.iter().map(|p| p.iter().map(|l| l.iter().map(conv).collect()).collect()).collect()),
        G::Collection(c) => G::Collection(c.iter().map(from_web_mercator).collect()),
    }
}

/// The features of a FlatGeobuf file.
pub fn read(bytes: &[u8]) -> Result<Imported, String> {
    let bad = || tr("That isn't a FlatGeobuf file, or it is damaged.").to_string();
    if !looks_like(bytes) {
        return Err(bad());
    }
    let size = le_u32(bytes, 8).ok_or_else(bad)? as usize;
    let head = bytes.get(12..12 + size).ok_or_else(bad)?;
    let header = read_header(Buf(head).root().ok_or_else(bad)?);
    let mut at = 12 + size + index_size(header.count, header.index_node_size) as usize;
    let mut out = Imported::default();
    let mut skipped = 0usize;
    while at + 4 <= bytes.len() && (header.count == 0 || (out.feats.len() + skipped) < header.count as usize) {
        let len = le_u32(bytes, at).ok_or_else(bad)? as usize;
        let Some(body) = bytes.get(at + 4..at + 4 + len) else { return Err(bad()) };
        at += 4 + len;
        let Some(feature) = Buf(body).root() else {
            skipped += 1;
            continue;
        };
        let geom = feature.table(0).and_then(|g| geometry(g, header.kind, 0));
        let props = properties(&header.columns, feature.bytes(1));
        // A feature may carry its own columns; the header's are what almost every file uses.
        out.feats.push(Feat { geom: if header.crs == 3857 { geom.map(|g| from_web_mercator(&g)) } else { geom }, props, id: None });
    }
    if skipped > 0 {
        out.notes.push(tf!("{skipped} features could not be read and were skipped."));
    }
    if !matches!(header.crs, 0 | 4326 | 4269 | 3857 | 4979) {
        let code = header.crs;
        out.notes.push(tf!("The file's coordinates are in EPSG:{code}, not longitude and latitude; they were put on the map as they are."));
    }
    if out.feats.is_empty() {
        return Err(tr("There are no features in that FlatGeobuf file.").to_string());
    }
    Ok(out)
}

#[cfg(test)]
#[path = "geo_fgb_tests.rs"]
mod tests;
