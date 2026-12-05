//! Things done with a picture's report without drawing: the report as text and JSON, and a picture turned the right
//! way up by its EXIF orientation.

use crate::i18n::tr;
use crate::image_meta::{Report, Table};
use serde_json::{json, Map, Value};

/// The report as plain text: the summary, then each section's rows and tables as tab-separated lines.
pub fn report_text(r: &Report) -> String {
    let mut s = String::new();
    for (k, v) in &r.summary {
        s += &format!("{k}: {v}\n");
    }
    for sec in &r.sections {
        s += &format!("\n== {} ==\n", sec.title);
        for (k, v) in &sec.rows {
            s += &format!("{k}: {v}\n");
        }
        for t in &sec.tables {
            s += &format!("\n{}\n{}", t.title, table_tsv(t));
        }
    }
    s
}

pub fn table_tsv(t: &Table) -> String {
    let clean = |c: &str| c.replace(['\t', '\n', '\r'], " ");
    let mut s = t.columns.iter().map(|c| clean(c)).collect::<Vec<_>>().join("\t") + "\n";
    for r in &t.rows {
        s += &r.iter().map(|c| clean(c)).collect::<Vec<_>>().join("\t");
        s.push('\n');
    }
    s
}

/// The report as JSON: the summary as an object, the sections with their rows as objects and each table's rows as
/// objects keyed by column.
pub fn report_json(r: &Report) -> String {
    let mut summary = Map::new();
    for (k, v) in &r.summary {
        summary.insert(k.clone(), json!(v));
    }
    let sections: Vec<Value> = r
        .sections
        .iter()
        .map(|s| {
            let mut rows = Map::new();
            for (k, v) in &s.rows {
                rows.insert(k.clone(), json!(v));
            }
            let tables: Vec<Value> = s
                .tables
                .iter()
                .map(|t| {
                    let rows: Vec<Value> = t
                        .rows
                        .iter()
                        .map(|row| {
                            let mut o = Map::new();
                            for (i, c) in t.columns.iter().enumerate() {
                                o.insert(c.clone(), json!(row.get(i).cloned().unwrap_or_default()));
                            }
                            Value::Object(o)
                        })
                        .collect();
                    json!({"title": t.title, "columns": t.columns, "rows": rows})
                })
                .collect();
            json!({"title": s.title, "fields": rows, "tables": tables})
        })
        .collect();
    let mut o = Map::new();
    o.insert("summary".into(), Value::Object(summary));
    o.insert("sections".into(), Value::Array(sections));
    if let Some((lat, lon, alt)) = r.location {
        o.insert("location".into(), json!({"latitude": lat, "longitude": lon, "altitude_m": alt}));
    }
    if let Some(n) = r.orientation {
        o.insert("orientation".into(), json!(n));
    }
    if let Some(ai) = &r.ai {
        o.insert("ai".into(), json!({"kind": match ai.kind { crate::image_meta::AiKind::Generated => "generated", crate::image_meta::AiKind::Edited => "edited" }, "evidence": ai.evidence}));
    }
    o.insert("embedded_pictures".into(), json!(r.embedded.iter().map(|(l, b)| json!({"label": l, "bytes": b.len()})).collect::<Vec<_>>()));
    serde_json::to_string_pretty(&Value::Object(o)).unwrap_or_default()
}

/// A GeoJSON file with one point, for "Show on a map".
pub fn geojson_point(lat: f64, lon: f64, alt: Option<f64>, name: &str) -> String {
    let mut coords = vec![json!(lon), json!(lat)];
    if let Some(a) = alt {
        coords.push(json!(a));
    }
    serde_json::to_string_pretty(&json!({"type": "FeatureCollection", "features": [{"type": "Feature", "properties": {"name": name}, "geometry": {"type": "Point", "coordinates": coords}}]})).unwrap_or_default()
}

/// A picture as EXIF's orientation (1 to 8) says it should be seen.
pub fn orient(p: &crate::pictures::Picture, orientation: u16) -> crate::pictures::Picture {
    if !(2..=8).contains(&orientation) {
        return p.clone();
    }
    let (w, h) = (p.width, p.height);
    let swap = orientation >= 5;
    let (nw, nh) = if swap { (h, w) } else { (w, h) };
    let mut rgba = vec![0u8; p.rgba.len()];
    for y in 0..nh {
        for x in 0..nw {
            let (sx, sy) = match orientation {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (w - 1 - y, h - 1 - x),
                _ => (w - 1 - y, x),
            };
            let (from, to) = ((sy * w + sx) * 4, (y * nw + x) * 4);
            rgba[to..to + 4].copy_from_slice(&p.rgba[from..from + 4]);
        }
    }
    crate::pictures::Picture { width: nw, height: nh, rgba, aspect: p.aspect, info: p.info.clone(), cycling: None }
}

/// What EXIF's orientation number means, for the note beside the picture.
pub fn orientation_note(o: u16) -> String {
    match o {
        1 => tr("normal").to_string(),
        2 => tr("mirrored left to right").to_string(),
        3 => tr("turned upside down").to_string(),
        4 => tr("mirrored top to bottom").to_string(),
        5 => tr("turned a quarter and mirrored").to_string(),
        6 => tr("turned a quarter clockwise").to_string(),
        7 => tr("turned a quarter anticlockwise and mirrored").to_string(),
        _ => tr("turned a quarter anticlockwise").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orientation_six_turns_clockwise() {
        let mut p = crate::pictures::Picture { width: 2, height: 1, rgba: vec![1, 0, 0, 255, 2, 0, 0, 255], aspect: 1.0, info: Vec::new(), cycling: None };
        let q = orient(&p, 6);
        assert_eq!((q.width, q.height), (1, 2));
        assert_eq!(q.rgba[0], 1);
        assert_eq!(q.rgba[4], 2);
        p.width = 2;
        assert_eq!(orient(&p, 3).rgba[0], 2);
    }

    #[test]
    fn json_and_geojson() {
        let r = Report { summary: vec![("Size".into(), "1".into())], ..Report::default() };
        assert!(report_json(&r).contains("\"Size\""));
        assert!(geojson_point(1.0, 2.0, None, "a").contains("[\n          2.0,\n          1.0\n        ]"));
    }
}
