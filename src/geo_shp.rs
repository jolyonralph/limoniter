//! ESRI Shapefiles, read and written without a library: the .shp (point, multipoint, polyline, polygon, with Z or M,
//! polygons' rings sorted into outers and holes by their winding and where they lie), the .dbf attributes, the .prj's
//! name (coordinates are never reprojected: a file that isn't WGS 84 is said to be so) and the .cpg's encoding.
//! Also the small ZIP writer (stored or deflated files) used for zipped Shapefiles and KMZ.

use crate::geo_formats::{Feat, G, Imported, P};
use crate::i18n::{tf, tr};
use serde_json::{Map, Number, Value};
use std::collections::BTreeMap;

// ---------------------------------------------------------------------------------------------------------------
// ZIP, writing

/// A ZIP archive of the files (deflated where that's smaller).
pub fn zip_write(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (name, data) in files {
        let crc = crate::binary_tools::crc32(data);
        let packed = miniz_oxide::deflate::compress_to_vec(data, 6);
        let (method, body) = if packed.len() < data.len() { (8u16, packed) } else { (0u16, data.clone()) };
        let offset = out.len() as u32;
        let nm = name.as_bytes();
        let mut common = Vec::new();
        common.extend(20u16.to_le_bytes());
        common.extend(0x0800u16.to_le_bytes());
        common.extend(method.to_le_bytes());
        common.extend(0u16.to_le_bytes());
        common.extend(0x0021u16.to_le_bytes());
        common.extend(crc.to_le_bytes());
        common.extend((body.len() as u32).to_le_bytes());
        common.extend((data.len() as u32).to_le_bytes());
        common.extend((nm.len() as u16).to_le_bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&common);
        out.extend(0u16.to_le_bytes());
        out.extend(nm);
        out.extend(&body);
        central.extend(b"PK\x01\x02");
        central.extend(20u16.to_le_bytes());
        central.extend(&common);
        central.extend(0u16.to_le_bytes());
        central.extend(0u16.to_le_bytes());
        central.extend(0u16.to_le_bytes());
        central.extend(0u16.to_le_bytes());
        central.extend(0u32.to_le_bytes());
        central.extend(offset.to_le_bytes());
        central.extend(nm);
    }
    let start = out.len() as u32;
    out.extend(&central);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

// ---------------------------------------------------------------------------------------------------------------
// Reading

struct Cur<'a> {
    b: &'a [u8],
    i: usize,
}

impl Cur<'_> {
    fn i32(&mut self) -> Option<i32> {
        let v = i32::from_le_bytes(self.b.get(self.i..self.i + 4)?.try_into().ok()?);
        self.i += 4;
        Some(v)
    }
    fn f64(&mut self) -> Option<f64> {
        let v = f64::from_le_bytes(self.b.get(self.i..self.i + 8)?.try_into().ok()?);
        self.i += 8;
        Some(v)
    }
    fn skip(&mut self, n: usize) {
        self.i += n;
    }
}

fn area2(r: &[P]) -> f64 {
    r.windows(2).map(|w| w[0].x * w[1].y - w[1].x * w[0].y).sum()
}

fn inside(ring: &[P], p: &P) -> bool {
    let mut c = false;
    let mut j = ring.len().wrapping_sub(1);
    for i in 0..ring.len() {
        let (a, b) = (&ring[i], &ring[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            c = !c;
        }
        j = i;
    }
    c
}

fn closed(mut r: Vec<P>) -> Vec<P> {
    if r.first().zip(r.last()).is_some_and(|(a, b)| a.x != b.x || a.y != b.y) {
        r.push(r[0]);
    }
    r
}

/// Rings in a shapefile polygon (clockwise outers, counterclockwise holes) as GeoJSON polygons (the other way round).
fn polygons(rings: Vec<Vec<P>>) -> Vec<Vec<Vec<P>>> {
    let rings: Vec<Vec<P>> = rings.into_iter().map(closed).filter(|r| r.len() >= 4).collect();
    // Shapefile outers are clockwise (negative area). A file with none of those is taken the other way round.
    let any_cw = rings.iter().any(|r| area2(r) < 0.0);
    let is_outer = |r: &Vec<P>| if any_cw { area2(r) <= 0.0 } else { area2(r) >= 0.0 };
    let (mut outers, mut holes): (Vec<Vec<P>>, Vec<Vec<P>>) = (Vec::new(), Vec::new());
    for r in rings {
        if is_outer(&r) { outers.push(r) } else { holes.push(r) }
    }
    let mut polys: Vec<Vec<Vec<P>>> = outers.into_iter().map(|mut o| {
        if area2(&o) < 0.0 {
            o.reverse();
        }
        vec![o]
    }).collect();
    for mut h in holes {
        let target = polys.iter().enumerate().filter(|(_, p)| inside(&p[0], &h[0])).min_by(|a, b| area2(&a.1[0]).abs().total_cmp(&area2(&b.1[0]).abs())).map(|(i, _)| i);
        match target {
            Some(i) => {
                if area2(&h) > 0.0 {
                    h.reverse();
                }
                polys[i].push(h);
            }
            None => {
                // A hole with no outer: kept as a polygon of its own rather than lost.
                if area2(&h) < 0.0 {
                    h.reverse();
                }
                polys.push(vec![h]);
            }
        }
    }
    polys
}

/// The geometries of a .shp, in record order (a null shape is None), and what couldn't be read.
pub fn read_shp(b: &[u8]) -> Result<(Vec<Option<G>>, Vec<String>), String> {
    if b.len() < 100 || b[0..4] != [0, 0, 0x27, 0x0A] {
        return Err(tr("That isn't a Shapefile: the .shp header is missing.").to_string());
    }
    let end = (u32::from_be_bytes([b[24], b[25], b[26], b[27]]) as usize * 2).clamp(100, b.len());
    let (mut at, mut out, mut unsupported) = (100usize, Vec::new(), 0usize);
    while at + 8 <= end {
        let words = u32::from_be_bytes([b[at + 4], b[at + 5], b[at + 6], b[at + 7]]) as usize;
        let body = &b[at + 8..(at + 8 + words * 2).min(b.len())];
        at += 8 + words * 2;
        let mut c = Cur { b: body, i: 0 };
        let Some(kind) = c.i32() else { break };
        let z_type = matches!(kind, 11 | 13 | 15 | 18);
        let shape = (|| -> Option<Option<G>> {
            Some(match kind {
                0 => None,
                1 | 11 | 21 => {
                    let (x, y) = (c.f64()?, c.f64()?);
                    let z = if kind == 11 { c.f64() } else { None };
                    Some(G::Point(P::xyz(x, y, z)))
                }
                8 | 18 | 28 => {
                    c.skip(32);
                    let n = usize::try_from(c.i32()?).ok().filter(|n| *n * 16 <= body.len())?;
                    let mut pts: Vec<P> = (0..n).map(|_| Some(P::new(c.f64()?, c.f64()?))).collect::<Option<_>>()?;
                    if z_type {
                        c.skip(16);
                        for p in &mut pts {
                            p.z = c.f64();
                        }
                    }
                    Some(G::MultiPoint(pts))
                }
                3 | 5 | 13 | 15 | 23 | 25 => {
                    c.skip(32);
                    let (np, n) = (usize::try_from(c.i32()?).ok()?, usize::try_from(c.i32()?).ok()?);
                    if np > body.len() / 4 || n * 16 > body.len() {
                        return None;
                    }
                    let parts: Vec<usize> = (0..np).map(|_| usize::try_from(c.i32()?).ok()).collect::<Option<_>>()?;
                    let mut pts: Vec<P> = (0..n).map(|_| Some(P::new(c.f64()?, c.f64()?))).collect::<Option<_>>()?;
                    if z_type {
                        c.skip(16);
                        for p in &mut pts {
                            p.z = c.f64();
                        }
                    }
                    let parts: Vec<Vec<P>> = (0..np)
                        .map(|i| {
                            let (s, e) = (parts[i].min(n), parts.get(i + 1).copied().unwrap_or(n).min(n));
                            pts[s..e.max(s)].to_vec()
                        })
                        .filter(|p| !p.is_empty())
                        .collect();
                    if matches!(kind, 3 | 13 | 23) {
                        Some(if parts.len() == 1 { G::Line(parts.into_iter().next()?) } else { G::MultiLine(parts) })
                    } else {
                        let mut ps = polygons(parts);
                        Some(if ps.len() == 1 { G::Polygon(ps.remove(0)) } else { G::MultiPolygon(ps) })
                    }
                }
                _ => {
                    unsupported += 1;
                    None
                }
            })
        })();
        out.push(shape.flatten());
    }
    let mut notes = Vec::new();
    if unsupported > 0 {
        notes.push(tf!("{unsupported} shapes (multipatch or an unknown kind) can't be read and were left empty."));
    }
    Ok((out, notes))
}

/// A .dbf's rows, each as its properties (None for a record marked deleted).
pub fn read_dbf(b: &[u8], cpg: Option<&str>) -> Result<Vec<Option<Map<String, Value>>>, String> {
    if b.len() < 33 {
        return Err(tr("That .dbf is too short to be a table.").to_string());
    }
    let (n, head, rec) = (u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as usize, usize::from(u16::from_le_bytes([b[8], b[9]])), usize::from(u16::from_le_bytes([b[10], b[11]])));
    let mut fields = Vec::new();
    let mut at = 32;
    while at + 32 <= head.min(b.len()) && b[at] != 0x0D {
        let f = &b[at..at + 32];
        let name_end = f[..11].iter().position(|c| *c == 0).unwrap_or(11);
        fields.push((String::from_utf8_lossy(&f[..name_end]).trim().to_string(), f[11] as char, usize::from(f[16]), usize::from(f[17])));
        at += 32;
    }
    let utf8_declared = cpg.is_some_and(|c| {
        let c = c.trim().to_uppercase();
        c.contains("UTF") || c.contains("65001")
    });
    let decode = |raw: &[u8]| -> String {
        match std::str::from_utf8(raw) {
            Ok(s) => s.to_string(),
            Err(_) if utf8_declared => String::from_utf8_lossy(raw).into_owned(),
            Err(_) => raw.iter().map(|c| char::from(*c)).collect(),
        }
    };
    let mut rows = Vec::new();
    for i in 0..n {
        let start = head + i * rec;
        let Some(r) = b.get(start..start + rec) else { break };
        if r[0] == b'*' {
            rows.push(None);
            continue;
        }
        let mut props = Map::new();
        let mut o = 1;
        for (name, kind, len, dec) in &fields {
            let Some(raw) = r.get(o..o + len) else { break };
            o += len;
            let text = decode(raw);
            let t = text.trim_matches(|c: char| c == ' ' || c == '\0');
            let v = match kind {
                'C' => (!t.is_empty()).then(|| Value::String(t.to_string())),
                'N' | 'F' => {
                    if t.is_empty() || t.starts_with('*') {
                        None
                    } else if *dec == 0 {
                        t.parse::<i64>().ok().map(Value::from).or_else(|| t.parse::<f64>().ok().and_then(Number::from_f64).map(Value::Number))
                    } else {
                        t.parse::<f64>().ok().and_then(Number::from_f64).map(Value::Number)
                    }
                }
                'L' => match t.chars().next() {
                    Some('Y' | 'y' | 'T' | 't') => Some(Value::Bool(true)),
                    Some('N' | 'n' | 'F' | 'f') => Some(Value::Bool(false)),
                    _ => None,
                },
                'D' => (t.len() == 8 && t.bytes().all(|c| c.is_ascii_digit())).then(|| Value::String(format!("{}-{}-{}", &t[0..4], &t[4..6], &t[6..8]))),
                'I' | '+' => raw.get(..4).map(|x| Value::from(i32::from_le_bytes([x[0], x[1], x[2], x[3]]))),
                'O' | 'B' if raw.len() == 8 => Number::from_f64(f64::from_le_bytes(raw.try_into().unwrap_or([0; 8]))).map(Value::Number),
                'Y' if raw.len() == 8 => Number::from_f64(i64::from_le_bytes(raw.try_into().unwrap_or([0; 8])) as f64 / 10000.0).map(Value::Number),
                'T' | '@' if raw.len() == 8 => {
                    let (day, ms) = (i32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]), u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]));
                    (day > 0).then(|| {
                        let (y, m, d) = crate::data_view::civil_from_days(i64::from(day) - 2_440_588);
                        let s = ms / 1000;
                        Value::String(format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60))
                    })
                }
                _ => None,
            };
            if let Some(v) = v {
                props.insert(name.clone(), v);
            }
        }
        rows.push(Some(props));
    }
    Ok(rows)
}

/// The coordinate system's name from a .prj, and whether it is WGS 84 in degrees.
pub fn prj_info(prj: &str) -> (String, bool) {
    let name_after = |key: &str| prj.find(key).and_then(|i| prj[i + key.len()..].split('"').next()).map(str::to_string);
    let projected = prj.contains("PROJCS[") || prj.contains("PROJCRS[");
    let name = name_after("PROJCS[\"").or_else(|| name_after("PROJCRS[\"")).or_else(|| name_after("GEOGCS[\"")).or_else(|| name_after("GEOGCRS[\"")).unwrap_or_else(|| prj.chars().take(40).collect());
    let up = prj.to_uppercase();
    (name, !projected && (up.contains("WGS_1984") || up.contains("WGS 84") || up.contains("WGS84")))
}

const WGS84_PRJ: &str = "GEOGCS[\"GCS_WGS_1984\",DATUM[\"D_WGS_1984\",SPHEROID[\"WGS_1984\",6378137.0,298.257223563]],PRIMEM[\"Greenwich\",0.0],UNIT[\"Degree\",0.0174532925199433]]";

fn stem_of(name: &str) -> String {
    let base = name.to_lowercase();
    base.rsplit_once('.').map_or(base.clone(), |(s, _)| s.to_string())
}

/// Shapefiles from their parts (any of .shp .dbf .prj .cpg, grouped by name).
pub fn read_parts(files: &[(String, Vec<u8>)]) -> Result<Imported, String> {
    let mut groups: BTreeMap<String, Vec<&(String, Vec<u8>)>> = BTreeMap::new();
    for f in files {
        groups.entry(stem_of(&f.0)).or_default().push(f);
    }
    let mut out = Imported::default();
    let (many, mut problems) = (groups.len() > 1, Vec::new());
    for (stem, parts) in groups {
        let get = |ext: &str| parts.iter().find(|p| p.0.to_lowercase().ends_with(ext)).map(|p| &p.1);
        let label = stem.rsplit(['/', '\\']).next().unwrap_or(&stem).to_string();
        let Some(shp) = get(".shp") else {
            problems.push(tf!("{label}: there is no .shp file with it."));
            continue;
        };
        let (shapes, mut notes) = match read_shp(shp) {
            Ok(x) => x,
            Err(e) => {
                problems.push(format!("{label}: {e}"));
                continue;
            }
        };
        let cpg = get(".cpg").map(|c| String::from_utf8_lossy(c).into_owned());
        let rows = match get(".dbf") {
            Some(d) => read_dbf(d, cpg.as_deref()).unwrap_or_else(|e| {
                notes.push(e);
                Vec::new()
            }),
            None => {
                notes.push(tr("There is no .dbf file, so the features have no properties.").to_string());
                Vec::new()
            }
        };
        match get(".prj") {
            Some(p) => {
                let (name, wgs) = prj_info(&String::from_utf8_lossy(p));
                notes.push(if wgs { tf!("Coordinate system: {name} (WGS 84).") } else { tf!("Coordinate system: {name}. It isn't WGS 84 and was not converted, so the features may be in the wrong place.") });
            }
            None => notes.push(tr("There is no .prj file; the coordinates are taken to be WGS 84 degrees.").to_string()),
        }
        for (i, g) in shapes.into_iter().enumerate() {
            let props = match rows.get(i) {
                Some(Some(p)) => p.clone(),
                Some(None) => continue,
                None => Map::new(),
            };
            out.feats.push(Feat { geom: g, props, id: None });
        }
        out.notes.extend(notes.into_iter().map(|n| if many { format!("{label}: {n}") } else { n }));
    }
    if out.feats.is_empty() {
        return Err(if problems.is_empty() { tr("That Shapefile holds no shapes.").to_string() } else { problems.join("\n") });
    }
    out.notes.extend(problems);
    Ok(out)
}

/// A ZIP of map files (a zipped Shapefile, or other formats inside), or a lone .shp.
pub fn read_zip_or_shp(name: &str, bytes: &[u8]) -> Result<Imported, String> {
    if bytes.starts_with(b"PK") {
        let zip = crate::media::zip::Zip::open(std::sync::Arc::new(bytes.to_vec())).map_err(|_| tr("That ZIP archive can't be read.").to_string())?;
        let mut files = Vec::new();
        for n in zip.file_names().into_iter().filter(|n| !n.starts_with("__MACOSX")) {
            if let Some(Ok(d)) = zip.read_path(&n) {
                files.push((n, d));
            }
        }
        if files.is_empty() {
            return Err(tr("That ZIP archive has no files.").to_string());
        }
        if crate::geo_gtfs::is_feed(&files.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>()) {
            return crate::geo_gtfs::read(bytes);
        }
        return crate::geo_formats::import_files(files, &crate::geo_formats::Options::default());
    }
    read_parts(&[(name.to_string(), bytes.to_vec())])
}

// ---------------------------------------------------------------------------------------------------------------
// Writing

#[derive(Clone, Copy, PartialEq)]
enum Set {
    Points,
    MultiPoints,
    Lines,
    Polygons,
}

fn dbf_name(raw: &str, used: &mut Vec<String>) -> String {
    let mut n = String::new();
    for c in raw.chars() {
        if n.len() + c.len_utf8() > 10 {
            break;
        }
        n.push(c);
    }
    if n.is_empty() {
        n = "FIELD".into();
    }
    let base = n.clone();
    let mut k = 1;
    while used.contains(&n) {
        let suffix = format!("_{k}");
        n = format!("{}{suffix}", base.chars().take(10 - suffix.len()).collect::<String>());
        k += 1;
    }
    used.push(n.clone());
    n
}

fn write_dbf(rows: &[Map<String, Value>], notes: &mut Vec<String>) -> Vec<u8> {
    let mut keys: Vec<String> = Vec::new();
    for r in rows {
        for k in r.keys() {
            if !keys.contains(k) {
                keys.push(k.clone());
            }
        }
    }
    // Field kinds: numbers and booleans keep theirs when every value has it, else text.
    struct Field {
        key: String,
        name: String,
        kind: u8,
        len: usize,
        dec: usize,
    }
    let mut used = Vec::new();
    let mut fields: Vec<Field> = Vec::new();
    let as_text = |v: &Value| match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let mut cut = 0;
    for k in &keys {
        let vals: Vec<&Value> = rows.iter().filter_map(|r| r.get(k)).filter(|v| !v.is_null()).collect();
        let all = |f: &dyn Fn(&Value) -> bool| !vals.is_empty() && vals.iter().all(|v| f(v));
        let name = dbf_name(k, &mut used);
        let f = if all(&|v| v.is_i64()) {
            Field { key: k.clone(), name, kind: b'N', len: vals.iter().map(|v| v.to_string().len()).max().unwrap_or(1).min(18), dec: 0 }
        } else if all(&|v| v.is_number()) {
            Field { key: k.clone(), name, kind: b'N', len: 24, dec: 10 }
        } else if all(&|v| v.is_boolean()) {
            Field { key: k.clone(), name, kind: b'L', len: 1, dec: 0 }
        } else {
            let longest = vals.iter().map(|v| as_text(v).len()).max().unwrap_or(1);
            if longest > 254 {
                cut += 1;
            }
            Field { key: k.clone(), name, kind: b'C', len: longest.clamp(1, 254), dec: 0 }
        };
        fields.push(f);
    }
    if cut > 0 {
        notes.push(tf!("{cut} text properties were longer than a Shapefile allows (254 bytes) and were cut."));
    }
    if fields.is_empty() {
        fields.push(Field { key: String::new(), name: "FID".into(), kind: b'N', len: 10, dec: 0 });
    }
    let rec_len: usize = 1 + fields.iter().map(|f| f.len).sum::<usize>();
    let head_len = 32 + 32 * fields.len() + 1;
    let (y, m, d) = crate::data_view::civil_from_days(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| (d.as_secs() / 86400) as i64));
    let mut out = vec![0x03, (y - 1900).clamp(0, 255) as u8, m as u8, d as u8];
    out.extend((rows.len() as u32).to_le_bytes());
    out.extend((head_len as u16).to_le_bytes());
    out.extend((rec_len as u16).to_le_bytes());
    out.resize(32, 0);
    for f in &fields {
        let mut d = [0u8; 32];
        d[..f.name.len()].copy_from_slice(f.name.as_bytes());
        d[11] = f.kind;
        d[16] = f.len as u8;
        d[17] = f.dec as u8;
        out.extend(d);
    }
    out.push(0x0D);
    for (i, r) in rows.iter().enumerate() {
        out.push(b' ');
        for f in &fields {
            let mut cell: Vec<u8> = match (f.kind, r.get(&f.key).filter(|v| !v.is_null())) {
                (_, None) if f.key.is_empty() => format!("{:>w$}", i + 1, w = f.len).into_bytes(),
                (b'L', None) => b"?".to_vec(),
                (_, None) => vec![b' '; f.len],
                (b'N', Some(v)) => {
                    let n = v.as_f64().unwrap_or(0.0);
                    let t = if f.dec == 0 { v.to_string() } else { format!("{n:.10}") };
                    format!("{t:>w$}", w = f.len).into_bytes()
                }
                (b'L', Some(v)) => vec![if v.as_bool() == Some(true) { b'T' } else { b'F' }],
                (_, Some(v)) => {
                    let mut t = as_text(v);
                    while t.len() > f.len {
                        t.pop();
                    }
                    t.into_bytes()
                }
            };
            cell.resize(f.len, b' ');
            out.extend(cell);
        }
    }
    out.push(0x1A);
    out
}

fn be32(v: usize) -> [u8; 4] {
    (v as u32).to_be_bytes()
}

/// One .shp and its .shx for shapes of a kind. Rings are written outer clockwise, holes counterclockwise.
fn write_shp(set: Set, shapes: &[G]) -> (Vec<u8>, Vec<u8>) {
    let z = shapes.iter().any(|g| g.positions().iter().any(|p| p.z.is_some()));
    let kind: i32 = match (set, z) {
        (Set::Points, false) => 1,
        (Set::Points, true) => 11,
        (Set::MultiPoints, false) => 8,
        (Set::MultiPoints, true) => 18,
        (Set::Lines, false) => 3,
        (Set::Lines, true) => 13,
        (Set::Polygons, false) => 5,
        (Set::Polygons, true) => 15,
    };
    let (mut body, mut index) = (Vec::new(), Vec::new());
    let (mut min, mut max) = ([f64::MAX; 3], [f64::MIN; 3]);
    for (n, g) in shapes.iter().enumerate() {
        for p in g.positions() {
            min = [min[0].min(p.x), min[1].min(p.y), min[2].min(p.z.unwrap_or(0.0))];
            max = [max[0].max(p.x), max[1].max(p.y), max[2].max(p.z.unwrap_or(0.0))];
        }
        let parts: Vec<Vec<P>> = match g {
            G::Point(p) => vec![vec![*p]],
            G::MultiPoint(p) => vec![p.clone()],
            G::Line(l) => vec![l.clone()],
            G::MultiLine(ls) => ls.clone(),
            G::Polygon(rs) => oriented(rs),
            G::MultiPolygon(ps) => ps.iter().flat_map(|r| oriented(r)).collect(),
            G::Collection(_) => Vec::new(),
        };
        let all: Vec<P> = parts.iter().flatten().copied().collect();
        let mut rec: Vec<u8> = kind.to_le_bytes().to_vec();
        let f = |v: f64| v.to_le_bytes();
        let bbox = |rec: &mut Vec<u8>| {
            let (x0, y0, x1, y1) = all.iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |a, p| (a.0.min(p.x), a.1.min(p.y), a.2.max(p.x), a.3.max(p.y)));
            for v in [x0, y0, x1, y1] {
                rec.extend(f(v));
            }
        };
        let zs = |rec: &mut Vec<u8>| {
            let zv: Vec<f64> = all.iter().map(|p| p.z.unwrap_or(0.0)).collect();
            rec.extend(f(zv.iter().copied().fold(f64::MAX, f64::min)));
            rec.extend(f(zv.iter().copied().fold(f64::MIN, f64::max)));
            for v in zv {
                rec.extend(f(v));
            }
        };
        match set {
            Set::Points => {
                let p = all[0];
                rec.extend(f(p.x));
                rec.extend(f(p.y));
                if z {
                    rec.extend(f(p.z.unwrap_or(0.0)));
                    rec.extend(f(0.0));
                }
            }
            Set::MultiPoints => {
                bbox(&mut rec);
                rec.extend((all.len() as i32).to_le_bytes());
                for p in &all {
                    rec.extend(f(p.x));
                    rec.extend(f(p.y));
                }
                if z {
                    zs(&mut rec);
                }
            }
            Set::Lines | Set::Polygons => {
                bbox(&mut rec);
                rec.extend((parts.len() as i32).to_le_bytes());
                rec.extend((all.len() as i32).to_le_bytes());
                let mut at = 0;
                for p in &parts {
                    rec.extend((at as i32).to_le_bytes());
                    at += p.len();
                }
                for p in &all {
                    rec.extend(f(p.x));
                    rec.extend(f(p.y));
                }
                if z {
                    zs(&mut rec);
                }
            }
        }
        let at = 100 + body.len();
        index.extend(be32(at / 2));
        index.extend(be32(rec.len() / 2));
        body.extend(be32(n + 1));
        body.extend(be32(rec.len() / 2));
        body.extend(rec);
    }
    let header = |len: usize| {
        let mut h = vec![0u8; 100];
        h[0..4].copy_from_slice(&[0, 0, 0x27, 0x0A]);
        h[24..28].copy_from_slice(&be32(len / 2));
        h[28..32].copy_from_slice(&1000i32.to_le_bytes());
        h[32..36].copy_from_slice(&kind.to_le_bytes());
        for (i, v) in [min[0], min[1], max[0], max[1], if z { min[2] } else { 0.0 }, if z { max[2] } else { 0.0 }, 0.0, 0.0].iter().enumerate() {
            h[36 + i * 8..44 + i * 8].copy_from_slice(&v.to_le_bytes());
        }
        h
    };
    let mut shp = header(100 + body.len());
    shp.extend(body);
    let mut shx = header(100 + index.len());
    shx.extend(index);
    (shp, shx)
}

fn oriented(rings: &[Vec<P>]) -> Vec<Vec<P>> {
    rings
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let mut r = closed(r.clone());
            // Outer rings clockwise (negative area), holes counterclockwise.
            if (i == 0) == (area2(&r) > 0.0) {
                r.reverse();
            }
            r
        })
        .collect()
}

/// A ZIP holding a Shapefile for each kind of geometry present (named after the file, with _points, _lines and so on
/// when there are several), each with its .shx, .dbf, .prj and .cpg.
pub fn write_zip(feats: &[Feat], stem: &str) -> Result<(Vec<u8>, Vec<String>), String> {
    let mut sets: Vec<(Set, Vec<G>, Vec<Map<String, Value>>)> = Vec::new();
    let mut notes = Vec::new();
    let (mut none, mut split) = (0, 0);
    fn flatten(g: &G, out: &mut Vec<G>) {
        match g {
            G::Collection(c) => c.iter().for_each(|g| flatten(g, out)),
            g => out.push(g.clone()),
        }
    }
    for f in feats {
        let Some(g) = &f.geom else {
            none += 1;
            continue;
        };
        let mut parts = Vec::new();
        flatten(g, &mut parts);
        if matches!(g, G::Collection(_)) {
            split += 1;
        }
        for part in parts {
            let set = match &part {
                G::Point(_) => Set::Points,
                G::MultiPoint(_) => Set::MultiPoints,
                G::Line(_) | G::MultiLine(_) => Set::Lines,
                G::Polygon(_) | G::MultiPolygon(_) => Set::Polygons,
                G::Collection(_) => continue,
            };
            if part.positions().is_empty() {
                continue;
            }
            let i = sets.iter().position(|s| s.0 == set).unwrap_or_else(|| {
                sets.push((set, Vec::new(), Vec::new()));
                sets.len() - 1
            });
            sets[i].1.push(part);
            sets[i].2.push(f.props.clone());
        }
    }
    if sets.is_empty() {
        return Err(tr("There is nothing with a geometry to write.").to_string());
    }
    if none > 0 {
        notes.push(tf!("{none} features with no geometry were left out."));
    }
    if split > 0 {
        notes.push(tf!("{split} geometry collections were split into their parts."));
    }
    if sets.len() > 1 {
        notes.push(tr("A Shapefile holds one kind of geometry, so there is one set of files for each kind.").to_string());
    }
    let many = sets.len() > 1;
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for (set, shapes, rows) in &sets {
        let name = if many {
            format!("{stem}_{}", match set { Set::Points => "points", Set::MultiPoints => "multipoints", Set::Lines => "lines", Set::Polygons => "polygons" })
        } else {
            stem.to_string()
        };
        let (shp, shx) = write_shp(*set, shapes);
        files.push((format!("{name}.shp"), shp));
        files.push((format!("{name}.shx"), shx));
        files.push((format!("{name}.dbf"), write_dbf(rows, &mut notes)));
        files.push((format!("{name}.prj"), WGS84_PRJ.as_bytes().to_vec()));
        files.push((format!("{name}.cpg"), b"UTF-8".to_vec()));
    }
    Ok((zip_write(&files), notes))
}
