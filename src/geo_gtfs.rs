//! GTFS (a transit feed: a ZIP of comma-separated tables) as map features: each stop in `stops.txt` a point, each
//! shape in `shapes.txt` a line, named after its route where `trips.txt` and `routes.txt` say which. No window here.

use crate::geo_formats::{Feat, G, Imported, P, split_csv};
use crate::i18n::{tf, tr};
use serde_json::Value;
use std::collections::HashMap;

/// One table of the feed, as rows of named columns.
struct Table {
    header: Vec<String>,
    rows: Vec<Vec<String>>,
}

impl Table {
    fn read(bytes: &[u8]) -> Table {
        let text = String::from_utf8_lossy(bytes);
        let text = text.trim_start_matches('\u{FEFF}');
        let mut rows = split_csv(text, ',');
        rows.retain(|r| !(r.len() == 1 && r[0].trim().is_empty()));
        let header = if rows.is_empty() { Vec::new() } else { rows.remove(0).into_iter().map(|h| h.trim().to_string()).collect() };
        Table { header, rows }
    }

    fn column(&self, name: &str) -> Option<usize> {
        self.header.iter().position(|h| h == name)
    }
}

fn cell(row: &[String], at: Option<usize>) -> &str {
    at.and_then(|i| row.get(i)).map_or("", |s| s.trim())
}

/// Whether a ZIP's file names are a transit feed's.
pub fn is_feed(names: &[String]) -> bool {
    names.iter().any(|n| n.rsplit('/').next() == Some("stops.txt"))
}

/// Stops and shapes of a GTFS feed (a ZIP). Stops carry their name, code and so on; shapes the route they serve.
pub fn read(zip_bytes: &[u8]) -> Result<Imported, String> {
    let zip = crate::media::zip::Zip::open(std::sync::Arc::new(zip_bytes.to_vec())).map_err(|_| tr("That ZIP archive can't be read.").to_string())?;
    let names = zip.file_names();
    let find = |wanted: &str| names.iter().find(|n| n.rsplit('/').next() == Some(wanted)).and_then(|n| zip.read_path(n)).and_then(Result::ok);
    let mut out = Imported::default();

    // Which route each shape serves, and the routes' names.
    let mut shape_route: HashMap<String, String> = HashMap::new();
    if let Some(bytes) = find("trips.txt") {
        let t = Table::read(&bytes);
        let (shape, route) = (t.column("shape_id"), t.column("route_id"));
        for r in &t.rows {
            let (s, ro) = (cell(r, shape), cell(r, route));
            if !s.is_empty() && !ro.is_empty() {
                shape_route.entry(s.to_string()).or_insert_with(|| ro.to_string());
            }
        }
    }
    let mut routes: HashMap<String, (String, String, String)> = HashMap::new();
    if let Some(bytes) = find("routes.txt") {
        let t = Table::read(&bytes);
        let (id, short, long, colour) = (t.column("route_id"), t.column("route_short_name"), t.column("route_long_name"), t.column("route_color"));
        for r in &t.rows {
            routes.insert(cell(r, id).to_string(), (cell(r, short).to_string(), cell(r, long).to_string(), cell(r, colour).trim_start_matches('#').to_string()));
        }
    }

    // Shapes: points in order of their sequence number.
    if let Some(bytes) = find("shapes.txt") {
        let t = Table::read(&bytes);
        let (id, lat, lon, seq) = (t.column("shape_id"), t.column("shape_pt_lat"), t.column("shape_pt_lon"), t.column("shape_pt_sequence"));
        if id.is_some() && lat.is_some() && lon.is_some() {
            let mut shapes: Vec<(String, Vec<(f64, P)>)> = Vec::new();
            let mut index: HashMap<String, usize> = HashMap::new();
            for (n, r) in t.rows.iter().enumerate() {
                let (Ok(y), Ok(x)) = (cell(r, lat).parse::<f64>(), cell(r, lon).parse::<f64>()) else { continue };
                let order = cell(r, seq).parse::<f64>().unwrap_or(n as f64);
                let key = cell(r, id).to_string();
                let slot = *index.entry(key.clone()).or_insert_with(|| {
                    shapes.push((key, Vec::new()));
                    shapes.len() - 1
                });
                shapes[slot].1.push((order, P::new(x, y)));
            }
            for (key, mut pts) in shapes {
                pts.sort_by(|a, b| a.0.total_cmp(&b.0));
                let line: Vec<P> = pts.into_iter().map(|(_, p)| p).collect();
                if line.len() < 2 {
                    continue;
                }
                let mut f = Feat::new(G::Line(line)).with("shape_id", key.clone());
                if let Some((short, long, colour)) = shape_route.get(&key).and_then(|r| routes.get(r)) {
                    let name = if short.is_empty() { long.clone() } else { short.clone() };
                    if !name.is_empty() {
                        f.props.insert("name".into(), Value::String(name));
                    }
                    if colour.len() == 6 && colour.chars().all(|c| c.is_ascii_hexdigit()) {
                        f.props.insert("stroke".into(), Value::String(format!("#{colour}")));
                    }
                }
                out.feats.push(f);
            }
        }
    }

    // Stops.
    if let Some(bytes) = find("stops.txt") {
        let t = Table::read(&bytes);
        let (lat, lon) = (t.column("stop_lat"), t.column("stop_lon"));
        let (mut without, mut stops) = (0usize, 0usize);
        for r in &t.rows {
            let (Ok(y), Ok(x)) = (cell(r, lat).parse::<f64>(), cell(r, lon).parse::<f64>()) else {
                without += 1;
                continue;
            };
            let mut f = Feat::new(G::Point(P::new(x, y)));
            for (column, key) in [("stop_name", "name"), ("stop_id", "stop_id"), ("stop_code", "stop_code"), ("stop_desc", "description"), ("zone_id", "zone_id"), ("wheelchair_boarding", "wheelchair_boarding")] {
                let v = cell(r, t.column(column));
                if !v.is_empty() {
                    f.props.insert(key.into(), Value::String(v.to_string()));
                }
            }
            out.feats.push(f);
            stops += 1;
        }
        if without > 0 {
            out.notes.push(tf!("{without} stops have no position and were left out."));
        }
        if stops == 0 && lat.is_none() {
            out.notes.push(tr("stops.txt has no stop_lat and stop_lon columns.").to_string());
        }
    }
    if !out.feats.iter().any(|f| matches!(f.geom, Some(G::Line(_)))) {
        out.notes.push(tr("The feed has no shapes.txt, so only its stops are shown.").to_string());
    }
    if out.feats.is_empty() {
        return Err(tr("There are no stops or shapes in that transit feed.").to_string());
    }
    Ok(out)
}

#[cfg(test)]
#[path = "geo_gtfs_tests.rs"]
mod tests;
