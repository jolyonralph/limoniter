//! The XML map formats: KML and KMZ, GPX, TCX and OSM XML read; KML, KMZ and GPX written. Colours are carried as the
//! simplestyle properties (`stroke`, `stroke-width`, `stroke-opacity`, `fill`, `fill-opacity`, `marker-color`);
//! track times and heart rates as `coordinateProperties` (`times`, `heart`) the way other GeoJSON tools do.

use crate::geo_formats::{Feat, G, Imported, P, infer, num};
use crate::i18n::{tf, tr};
use roxmltree::{Document, Node};
use serde_json::{Map, Value};
use std::collections::HashMap;

type N<'a, 'b> = Node<'a, 'b>;

fn parse(text: &str) -> Result<Document<'_>, String> {
    let options = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    Document::parse_with_options(text.trim_start_matches('\u{FEFF}'), options).map_err(|e| tf!("That isn't XML that can be read: {e}"))
}

fn kids<'a, 'b>(n: N<'a, 'b>, name: &str) -> Vec<N<'a, 'b>> {
    n.children().filter(|c| c.is_element() && c.tag_name().name() == name).collect()
}
fn kid<'a, 'b>(n: N<'a, 'b>, name: &str) -> Option<N<'a, 'b>> {
    n.children().find(|c| c.is_element() && c.tag_name().name() == name)
}
fn text<'a>(n: N<'a, '_>, name: &str) -> Option<String> {
    kid(n, name).map(|c| c.text().unwrap_or("").trim().to_string()).filter(|s| !s.is_empty())
}
/// All the text inside an element (a description may hold CDATA and markup).
fn all_text(n: N<'_, '_>) -> String {
    n.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect::<String>().trim().to_string()
}

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            c if (c as u32) < 32 && !matches!(c, '\n' | '\t' | '\r') => {}
            c => o.push(c),
        }
    }
    o
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

// ---------------------------------------------------------------------------------------------------------------
// Colours

/// KML's aabbggrr as ("#rrggbb", opacity).
fn from_kml_color(c: &str) -> Option<(String, f64)> {
    let c = c.trim().trim_start_matches('#');
    if c.len() != 8 || !c.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let (a, b, g, r) = (u8::from_str_radix(&c[0..2], 16).ok()?, &c[2..4], &c[4..6], &c[6..8]);
    Some((format!("#{r}{g}{b}").to_lowercase(), round2(f64::from(a) / 255.0)))
}

fn to_kml_color(hex: &str, opacity: Option<f64>) -> Option<String> {
    let h = hex.trim().trim_start_matches('#');
    let h = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect::<String>() } else { h.to_string() };
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let a = (opacity.unwrap_or(1.0).clamp(0.0, 1.0) * 255.0).round() as u8;
    Some(format!("{a:02x}{}{}{}", &h[4..6], &h[2..4], &h[0..2]).to_lowercase())
}

const GARMIN: [(&str, &str); 16] = [
    ("black", "#000000"),
    ("darkred", "#8b0000"),
    ("darkgreen", "#006400"),
    ("darkyellow", "#808000"),
    ("darkblue", "#00008b"),
    ("darkmagenta", "#8b008b"),
    ("darkcyan", "#008b8b"),
    ("lightgray", "#d3d3d3"),
    ("darkgray", "#a9a9a9"),
    ("red", "#ff0000"),
    ("green", "#00ff00"),
    ("yellow", "#ffff00"),
    ("blue", "#0000ff"),
    ("magenta", "#ff00ff"),
    ("cyan", "#00ffff"),
    ("white", "#ffffff"),
];

fn put(props: &mut Map<String, Value>, k: &str, v: impl Into<Value>) {
    props.insert(k.to_string(), v.into());
}

// ---------------------------------------------------------------------------------------------------------------
// KML

fn kml_style(n: N<'_, '_>) -> Map<String, Value> {
    let mut m = Map::new();
    if let Some(ls) = kid(n, "LineStyle") {
        if let Some((hex, a)) = text(ls, "color").and_then(|c| from_kml_color(&c)) {
            put(&mut m, "stroke", hex);
            if a < 1.0 {
                put(&mut m, "stroke-opacity", a);
            }
        }
        if let Some(w) = text(ls, "width").and_then(|w| w.parse::<f64>().ok()) {
            put(&mut m, "stroke-width", w);
        }
    }
    if let Some(ps) = kid(n, "PolyStyle") {
        if let Some((hex, a)) = text(ps, "color").and_then(|c| from_kml_color(&c)) {
            put(&mut m, "fill", hex);
            put(&mut m, "fill-opacity", a);
        }
        if text(ps, "fill").as_deref() == Some("0") {
            put(&mut m, "fill-opacity", 0);
        }
    }
    if let Some(is) = kid(n, "IconStyle")
        && let Some((hex, _)) = text(is, "color").and_then(|c| from_kml_color(&c))
        && hex != "#ffffff"
    {
        put(&mut m, "marker-color", hex);
    }
    m
}

fn kml_coords(s: &str) -> Vec<P> {
    s.split_whitespace()
        .filter_map(|t| {
            let mut it = t.split(',').map(|x| x.trim().parse::<f64>());
            let (x, y) = (it.next()?.ok()?, it.next()?.ok()?);
            Some(P::xyz(x, y, it.next().and_then(Result::ok)))
        })
        .collect()
}

fn ring_of(n: N<'_, '_>) -> Option<Vec<P>> {
    let r = kid(n, "LinearRing")?;
    Some(kml_coords(&text(r, "coordinates")?))
}

/// The geometries inside a placemark or MultiGeometry; track times come out beside the first track.
fn kml_geoms(n: N<'_, '_>, times: &mut Vec<Value>) -> Vec<G> {
    let mut out = Vec::new();
    for c in n.children().filter(Node::is_element) {
        match c.tag_name().name() {
            "Point" => {
                if let Some(p) = text(c, "coordinates").map(|t| kml_coords(&t)).and_then(|v| v.first().copied()) {
                    out.push(G::Point(p));
                }
            }
            "LineString" | "LinearRing" => {
                if let Some(l) = text(c, "coordinates").map(|t| kml_coords(&t)).filter(|l| !l.is_empty()) {
                    out.push(G::Line(l));
                }
            }
            "Polygon" => {
                let mut rings = Vec::new();
                if let Some(o) = kid(c, "outerBoundaryIs").and_then(ring_of) {
                    rings.push(o);
                }
                for i in kids(c, "innerBoundaryIs") {
                    rings.extend(ring_of(i));
                }
                if !rings.is_empty() {
                    out.push(G::Polygon(rings));
                }
            }
            "MultiGeometry" => out.extend(G::join(kml_geoms(c, times))),
            "Track" => {
                let coords: Vec<P> = kids(c, "coord")
                    .iter()
                    .filter_map(|k| {
                        let v: Vec<f64> = k.text()?.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                        Some(P::xyz(*v.first()?, *v.get(1)?, v.get(2).copied()))
                    })
                    .collect();
                if !coords.is_empty() {
                    times.extend(kids(c, "when").iter().map(|w| Value::String(w.text().unwrap_or("").trim().to_string())));
                    out.push(G::Line(coords));
                }
            }
            "MultiTrack" => out.extend(G::join(kml_geoms(c, times))),
            _ => {}
        }
    }
    out
}

struct KmlCtx {
    styles: HashMap<String, Map<String, Value>>,
    out: Vec<Feat>,
    ignored: usize,
}

fn kml_placemark(ctx: &mut KmlCtx, n: N<'_, '_>, folder: &[String]) {
    let mut times = Vec::new();
    let geom = G::join(kml_geoms(n, &mut times));
    let mut props = Map::new();
    if let Some(v) = text(n, "name") {
        put(&mut props, "name", v);
    }
    if let Some(d) = kid(n, "description") {
        let d = all_text(d);
        if !d.is_empty() {
            put(&mut props, "description", d);
        }
    }
    if !folder.is_empty() {
        put(&mut props, "folder", folder.join("/"));
    }
    if let Some(w) = kid(n, "TimeStamp").and_then(|t| text(t, "when")) {
        put(&mut props, "timestamp", w);
    }
    if let Some(span) = kid(n, "TimeSpan") {
        if let Some(b) = text(span, "begin") {
            put(&mut props, "begin", b);
        }
        if let Some(e) = text(span, "end") {
            put(&mut props, "end", e);
        }
    }
    if let Some(ext) = kid(n, "ExtendedData") {
        for d in kids(ext, "Data") {
            if let Some(k) = d.attribute("name") {
                put(&mut props, k, infer(text(d, "value").as_deref().unwrap_or("")));
            }
        }
        for sd in kids(ext, "SchemaData") {
            for d in kids(sd, "SimpleData") {
                if let Some(k) = d.attribute("name") {
                    put(&mut props, k, infer(d.text().unwrap_or("").trim()));
                }
            }
        }
    }
    if !times.is_empty() {
        let mut cp = Map::new();
        cp.insert("times".into(), Value::Array(times));
        put(&mut props, "coordinateProperties", Value::Object(cp));
    }
    let style = match kid(n, "Style") {
        Some(s) => Some(kml_style(s)),
        None => text(n, "styleUrl").and_then(|u| ctx.styles.get(u.trim_start_matches('#')).cloned()),
    };
    if let Some(s) = style {
        for (k, v) in s {
            // A point has no fill or line; its own colour is the marker's.
            if matches!(geom, Some(G::Point(_))) && !k.starts_with("marker") {
                continue;
            }
            props.insert(k, v);
        }
    }
    ctx.out.push(Feat { geom, props, id: n.attribute("id").map(|i| Value::String(i.to_string())) });
}

fn kml_walk(ctx: &mut KmlCtx, n: N<'_, '_>, folder: &mut Vec<String>) {
    for c in n.children().filter(Node::is_element) {
        match c.tag_name().name() {
            "Folder" => {
                folder.push(text(c, "name").unwrap_or_default());
                kml_walk(ctx, c, folder);
                folder.pop();
            }
            "Document" => kml_walk(ctx, c, folder),
            "Placemark" => kml_placemark(ctx, c, folder),
            "NetworkLink" | "GroundOverlay" | "ScreenOverlay" | "PhotoOverlay" => ctx.ignored += 1,
            _ => {}
        }
    }
}

pub fn read_kml(src: &str) -> Result<Imported, String> {
    let doc = parse(src)?;
    let root = doc.root_element();
    if root.tag_name().name() != "kml" && root.tag_name().name() != "Document" && root.tag_name().name() != "Placemark" {
        return Err(tr("That isn't KML: its first element isn't kml.").to_string());
    }
    let mut ctx = KmlCtx { styles: HashMap::new(), out: Vec::new(), ignored: 0 };
    for s in doc.descendants().filter(|d| d.is_element() && d.tag_name().name() == "Style") {
        if let Some(id) = s.attribute("id") {
            ctx.styles.insert(id.to_string(), kml_style(s));
        }
    }
    for sm in doc.descendants().filter(|d| d.is_element() && d.tag_name().name() == "StyleMap") {
        let Some(id) = sm.attribute("id") else { continue };
        let normal = kids(sm, "Pair").into_iter().find(|p| text(*p, "key").as_deref() == Some("normal"));
        if let Some(target) = normal.and_then(|p| text(p, "styleUrl")).and_then(|u| ctx.styles.get(u.trim_start_matches('#')).cloned()) {
            ctx.styles.insert(id.to_string(), target);
        }
    }
    if root.tag_name().name() == "Placemark" {
        kml_placemark(&mut ctx, root, &[]);
    } else {
        let mut folder = Vec::new();
        kml_walk(&mut ctx, root, &mut folder);
    }
    if ctx.out.is_empty() {
        return Err(tr("There are no placemarks in that KML.").to_string());
    }
    let mut r = Imported::of(ctx.out);
    if ctx.ignored > 0 {
        let n = ctx.ignored;
        r.notes.push(tf!("{n} network links and overlays were left out; they aren't features."));
    }
    Ok(r)
}

pub fn read_kmz(bytes: &[u8]) -> Result<Imported, String> {
    let zip = crate::media::zip::Zip::open(std::sync::Arc::new(bytes.to_vec())).map_err(|_| tr("That isn't a KMZ file: it isn't a ZIP archive.").to_string())?;
    let names = zip.file_names();
    let pick = names.iter().find(|n| n.eq_ignore_ascii_case("doc.kml")).or_else(|| names.iter().find(|n| n.to_lowercase().ends_with(".kml"))).ok_or_else(|| tr("That KMZ has no KML file inside.").to_string())?;
    let data = zip.read_path(pick).ok_or_else(|| tr("That KMZ has no KML file inside.").to_string())??;
    read_kml(&String::from_utf8_lossy(&data))
}

// ---- writing KML

const STYLE_KEYS: [&str; 7] = ["stroke", "stroke-width", "stroke-opacity", "fill", "fill-opacity", "marker-color", "marker-size"];

fn style_key(f: &Feat) -> Option<String> {
    let parts: Vec<String> = STYLE_KEYS.iter().filter_map(|k| f.props.get(*k).map(|v| format!("{k}={v}"))).collect();
    (!parts.is_empty()).then(|| parts.join(";"))
}

fn style_xml(id: &str, f: &Feat) -> String {
    let get = |k: &str| f.props.get(k);
    let mut s = format!("<Style id=\"{id}\">");
    let opacity = |k: &str| get(k).and_then(Value::as_f64);
    if get("stroke").is_some() || get("stroke-width").is_some() {
        s.push_str("<LineStyle>");
        if let Some(c) = get("stroke").and_then(Value::as_str).and_then(|c| to_kml_color(c, opacity("stroke-opacity"))) {
            s.push_str(&format!("<color>{c}</color>"));
        }
        if let Some(w) = opacity("stroke-width") {
            s.push_str(&format!("<width>{}</width>", num(w)));
        }
        s.push_str("</LineStyle>");
    }
    if get("fill").is_some() || get("fill-opacity").is_some() {
        let hex = get("fill").and_then(Value::as_str).unwrap_or("#555555");
        s.push_str("<PolyStyle>");
        if let Some(c) = to_kml_color(hex, opacity("fill-opacity").or(Some(0.5))) {
            s.push_str(&format!("<color>{c}</color>"));
        }
        s.push_str("</PolyStyle>");
    }
    if let Some(c) = get("marker-color").and_then(Value::as_str).and_then(|c| to_kml_color(c, None)) {
        s.push_str(&format!("<IconStyle><color>{c}</color></IconStyle>"));
    }
    s.push_str("</Style>");
    s
}

fn kml_coord(p: &P) -> String {
    match p.z {
        Some(z) => format!("{},{},{}", num(p.x), num(p.y), num(z)),
        None => format!("{},{}", num(p.x), num(p.y)),
    }
}

fn kml_list(l: &[P]) -> String {
    l.iter().map(kml_coord).collect::<Vec<_>>().join(" ")
}

fn kml_polygon(rings: &[Vec<P>]) -> String {
    let mut s = String::from("<Polygon>");
    for (i, r) in rings.iter().enumerate() {
        let tag = if i == 0 { "outerBoundaryIs" } else { "innerBoundaryIs" };
        s.push_str(&format!("<{tag}><LinearRing><coordinates>{}</coordinates></LinearRing></{tag}>", kml_list(r)));
    }
    s.push_str("</Polygon>");
    s
}

fn kml_geometry(g: &G, times: Option<&[String]>) -> String {
    match g {
        G::Point(p) => format!("<Point><coordinates>{}</coordinates></Point>", kml_coord(p)),
        G::Line(l) => match times {
            Some(t) if t.len() == l.len() => {
                let mut s = String::from("<gx:Track>");
                for w in t {
                    s.push_str(&format!("<when>{}</when>", esc(w)));
                }
                for p in l {
                    s.push_str(&format!("<gx:coord>{} {}{}</gx:coord>", num(p.x), num(p.y), p.z.map(|z| format!(" {}", num(z))).unwrap_or_default()));
                }
                s + "</gx:Track>"
            }
            _ => format!("<LineString><coordinates>{}</coordinates></LineString>", kml_list(l)),
        },
        G::Polygon(r) => kml_polygon(r),
        G::MultiPoint(ps) => format!("<MultiGeometry>{}</MultiGeometry>", ps.iter().map(|p| kml_geometry(&G::Point(*p), None)).collect::<String>()),
        G::MultiLine(ls) => format!("<MultiGeometry>{}</MultiGeometry>", ls.iter().map(|l| kml_geometry(&G::Line(l.clone()), None)).collect::<String>()),
        G::MultiPolygon(ps) => format!("<MultiGeometry>{}</MultiGeometry>", ps.iter().map(|r| kml_polygon(r)).collect::<String>()),
        G::Collection(c) => format!("<MultiGeometry>{}</MultiGeometry>", c.iter().map(|g| kml_geometry(g, None)).collect::<String>()),
    }
}

/// The track times a feature carries (one line's `coordinateProperties.times`).
fn line_times(f: &Feat) -> Option<Vec<String>> {
    let t = f.props.get("coordinateProperties")?.get("times")?.as_array()?;
    t.iter().map(|v| v.as_str().map(str::to_string)).collect()
}

pub fn write_kml(feats: &[Feat], name: &str) -> (String, Vec<String>) {
    let mut styles: Vec<String> = Vec::new();
    let mut style_xmls = String::new();
    let mut body = String::new();
    let mut folder: Option<String> = None;
    for f in feats {
        let this = f.props.get("folder").and_then(Value::as_str).map(str::to_string);
        if this != folder {
            if folder.is_some() {
                body.push_str("</Folder>\n");
            }
            if let Some(n) = &this {
                body.push_str(&format!("<Folder><name>{}</name>\n", esc(n)));
            }
            folder = this;
        }
        body.push_str("<Placemark>");
        if let Some(n) = f.props.get("name") {
            body.push_str(&format!("<name>{}</name>", esc(&crate::geo_formats::text_of(n))));
        }
        if let Some(d) = f.props.get("description").or_else(|| f.props.get("desc")) {
            body.push_str(&format!("<description>{}</description>", esc(&crate::geo_formats::text_of(d))));
        }
        if let Some(key) = style_key(f) {
            let index = styles.iter().position(|k| *k == key).unwrap_or_else(|| {
                styles.push(key);
                style_xmls.push_str(&style_xml(&format!("s{}", styles.len()), f));
                style_xmls.push('\n');
                styles.len() - 1
            });
            body.push_str(&format!("<styleUrl>#s{}</styleUrl>", index + 1));
        }
        let extra: Vec<(&String, &Value)> = f.props.iter().filter(|(k, _)| !STYLE_KEYS.contains(&k.as_str()) && !matches!(k.as_str(), "name" | "description" | "desc" | "folder" | "coordinateProperties")).collect();
        if !extra.is_empty() {
            body.push_str("<ExtendedData>");
            for (k, v) in extra {
                body.push_str(&format!("<Data name=\"{}\"><value>{}</value></Data>", esc(k), esc(&crate::geo_formats::text_of(v))));
            }
            body.push_str("</ExtendedData>");
        }
        if let Some(g) = &f.geom {
            body.push_str(&kml_geometry(g, line_times(f).as_deref()));
        }
        body.push_str("</Placemark>\n");
    }
    if folder.is_some() {
        body.push_str("</Folder>\n");
    }
    let s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<kml xmlns=\"http://www.opengis.net/kml/2.2\" xmlns:gx=\"http://www.google.com/kml/ext/2.2\">\n<Document>\n<name>{}</name>\n{style_xmls}{body}</Document>\n</kml>\n",
        esc(name)
    );
    (s, Vec::new())
}

pub fn write_kmz(feats: &[Feat], name: &str) -> Vec<u8> {
    crate::geo_shp::zip_write(&[("doc.kml".to_string(), write_kml(feats, name).0.into_bytes())])
}

// ---------------------------------------------------------------------------------------------------------------
// GPX

#[derive(Default)]
struct Extras {
    times: Vec<Value>,
    heart: Vec<Value>,
    cadence: Vec<Value>,
    atemp: Vec<Value>,
}

fn gpx_point(n: N<'_, '_>, extras: &mut Extras) -> Option<P> {
    let (lat, lon) = (n.attribute("lat")?.parse::<f64>().ok()?, n.attribute("lon")?.parse::<f64>().ok()?);
    let ele = text(n, "ele").and_then(|e| e.parse::<f64>().ok());
    extras.times.push(text(n, "time").map_or(Value::Null, Value::String));
    let ext: Vec<N> = n.descendants().filter(|d| d.is_element()).collect();
    let find = |name: &str| ext.iter().find(|d| d.tag_name().name() == name).and_then(|d| d.text()).and_then(|t| t.trim().parse::<f64>().ok()).map_or(Value::Null, num);
    extras.heart.push(find("hr"));
    extras.cadence.push(find("cad"));
    extras.atemp.push(find("atemp"));
    Some(P::xyz(lon, lat, ele))
}

fn gpx_common(n: N<'_, '_>, props: &mut Map<String, Value>) {
    for k in ["name", "cmt", "desc", "src", "sym", "type", "time"] {
        if let Some(v) = text(n, k) {
            put(props, k, v);
        }
    }
    if let Some(l) = kid(n, "link").and_then(|l| l.attribute("href")) {
        put(props, "link", l);
    }
    if let Some(num_) = text(n, "number").and_then(|v| v.parse::<i64>().ok()) {
        put(props, "number", num_);
    }
    // Colours: gpx_style, Garmin's DisplayColor, or a plain colour element in the extensions.
    if let Some(ext) = kid(n, "extensions") {
        for d in ext.descendants().filter(Node::is_element) {
            let v = d.text().unwrap_or("").trim();
            match d.tag_name().name() {
                "color" if !v.is_empty() => {
                    let hex = if v.starts_with('#') { v.to_string() } else { format!("#{v}") };
                    if hex.len() == 7 {
                        put(props, "stroke", hex.to_lowercase());
                    }
                }
                "DisplayColor" => {
                    if let Some((_, hex)) = GARMIN.iter().find(|(name, _)| name.eq_ignore_ascii_case(v)) {
                        put(props, "stroke", *hex);
                    }
                }
                "opacity" => {
                    if let Ok(o) = v.parse::<f64>() {
                        put(props, "stroke-opacity", o);
                    }
                }
                "width" => {
                    if let Ok(w) = v.parse::<f64>() {
                        put(props, "stroke-width", w);
                    }
                }
                _ => {}
            }
        }
    }
}

fn coord_props(segments: &[Extras]) -> Option<Value> {
    let mut m = Map::new();
    for (key, pick) in [("times", 0), ("heart", 1), ("cadence", 2), ("atemp", 3)] {
        let get = |e: &Extras| match pick {
            0 => e.times.clone(),
            1 => e.heart.clone(),
            2 => e.cadence.clone(),
            _ => e.atemp.clone(),
        };
        if segments.iter().any(|s| get(s).iter().any(|v| !v.is_null())) {
            let v = if segments.len() == 1 { Value::Array(get(&segments[0])) } else { Value::Array(segments.iter().map(|s| Value::Array(get(s))).collect()) };
            m.insert(key.into(), v);
        }
    }
    (!m.is_empty()).then_some(Value::Object(m))
}

pub fn read_gpx(src: &str) -> Result<Imported, String> {
    let doc = parse(src)?;
    let root = doc.root_element();
    if root.tag_name().name() != "gpx" {
        return Err(tr("That isn't GPX: its first element isn't gpx.").to_string());
    }
    let mut feats = Vec::new();
    for w in kids(root, "wpt") {
        let mut ex = Extras::default();
        let Some(p) = gpx_point(w, &mut ex) else { continue };
        let mut props = Map::new();
        gpx_common(w, &mut props);
        feats.push(Feat { geom: Some(G::Point(p)), props, id: None });
    }
    for (parent, segs_tag, pt_tag) in [("rte", "", "rtept"), ("trk", "trkseg", "trkpt")] {
        for r in kids(root, parent) {
            let mut lines = Vec::new();
            let mut extras = Vec::new();
            let seg_nodes: Vec<N> = if segs_tag.is_empty() { vec![r] } else { kids(r, segs_tag) };
            for s in seg_nodes {
                let mut ex = Extras::default();
                let l: Vec<P> = kids(s, pt_tag).into_iter().filter_map(|p| gpx_point(p, &mut ex)).collect();
                if !l.is_empty() {
                    lines.push(l);
                    extras.push(ex);
                }
            }
            if lines.is_empty() {
                continue;
            }
            let mut props = Map::new();
            gpx_common(r, &mut props);
            if let Some(cp) = coord_props(&extras) {
                put(&mut props, "coordinateProperties", cp);
            }
            let geom = if lines.len() == 1 { G::Line(lines.remove(0)) } else { G::MultiLine(lines) };
            feats.push(Feat { geom: Some(geom), props, id: None });
        }
    }
    if feats.is_empty() {
        return Err(tr("There are no waypoints, routes or tracks in that GPX.").to_string());
    }
    Ok(Imported::of(feats))
}

fn gpx_text(f: &Feat, key: &str, tag: &str) -> String {
    f.props.get(key).map(|v| format!("<{tag}>{}</{tag}>", esc(&crate::geo_formats::text_of(v)))).unwrap_or_default()
}

/// A feature's text elements in GPX's order.
fn gpx_head(f: &Feat, with_time: bool) -> String {
    let mut s = String::new();
    if with_time {
        s.push_str(&gpx_text(f, "time", "time"));
    }
    s.push_str(&gpx_text(f, "name", "name"));
    s.push_str(&gpx_text(f, "cmt", "cmt"));
    let desc = if f.props.contains_key("desc") { "desc" } else { "description" };
    s.push_str(&gpx_text(f, desc, "desc"));
    s.push_str(&gpx_text(f, "src", "src"));
    if let Some(l) = f.props.get("link") {
        s.push_str(&format!("<link href=\"{}\"/>", esc(&crate::geo_formats::text_of(l))));
    }
    s
}

fn gpx_style(f: &Feat) -> String {
    let c = f.props.get("stroke").and_then(Value::as_str).map(|c| c.trim_start_matches('#').to_string());
    let (o, w) = (f.props.get("stroke-opacity").and_then(Value::as_f64), f.props.get("stroke-width").and_then(Value::as_f64));
    if c.is_none() && o.is_none() && w.is_none() {
        return String::new();
    }
    let mut s = String::from("<extensions><gpx_style:line>");
    if let Some(c) = c {
        s.push_str(&format!("<gpx_style:color>{}</gpx_style:color>", esc(&c.to_uppercase())));
    }
    if let Some(o) = o {
        s.push_str(&format!("<gpx_style:opacity>{}</gpx_style:opacity>", num(o)));
    }
    if let Some(w) = w {
        s.push_str(&format!("<gpx_style:width>{}</gpx_style:width>", num(w)));
    }
    s + "</gpx_style:line></extensions>"
}

fn cp_value(f: &Feat, key: &str, seg: usize, multi: bool, i: usize) -> Option<Value> {
    let a = f.props.get("coordinateProperties")?.get(key)?.as_array()?;
    let v = if multi { a.get(seg)?.as_array()?.get(i)? } else { a.get(i)? };
    (!v.is_null()).then(|| v.clone())
}

fn gpx_track(f: &Feat, segs: &[&Vec<P>], multi: bool) -> String {
    let mut s = format!("<trk>{}{}", gpx_head(f, false), gpx_text(f, "type", "type"));
    s.push_str(&gpx_style(f));
    for (si, seg) in segs.iter().enumerate() {
        s.push_str("<trkseg>");
        for (i, p) in seg.iter().enumerate() {
            s.push_str(&format!("<trkpt lat=\"{}\" lon=\"{}\">", num(p.y), num(p.x)));
            if let Some(z) = p.z {
                s.push_str(&format!("<ele>{}</ele>", num(z)));
            }
            if let Some(t) = cp_value(f, "times", si, multi, i) {
                s.push_str(&format!("<time>{}</time>", esc(&crate::geo_formats::text_of(&t))));
            }
            let ext: String = [("heart", "hr"), ("atemp", "atemp"), ("cadence", "cad")].iter().filter_map(|(k, tag)| cp_value(f, k, si, multi, i).map(|v| format!("<gpxtpx:{tag}>{}</gpxtpx:{tag}>", esc(&crate::geo_formats::text_of(&v))))).collect();
            if !ext.is_empty() {
                s.push_str(&format!("<extensions><gpxtpx:TrackPointExtension>{ext}</gpxtpx:TrackPointExtension></extensions>"));
            }
            s.push_str("</trkpt>");
        }
        s.push_str("</trkseg>");
    }
    s + "</trk>\n"
}

fn gpx_waypoint(f: &Feat, p: &P) -> String {
    let mut s = format!("<wpt lat=\"{}\" lon=\"{}\">", num(p.y), num(p.x));
    if let Some(z) = p.z {
        s.push_str(&format!("<ele>{}</ele>", num(z)));
    }
    s.push_str(&gpx_head(f, true));
    s.push_str(&gpx_text(f, "sym", "sym"));
    s.push_str(&gpx_text(f, "type", "type"));
    s + "</wpt>\n"
}

pub fn write_gpx(feats: &[Feat], name: &str) -> (String, Vec<String>) {
    let (mut waypoints, mut tracks) = (String::new(), String::new());
    let (mut rings, mut none) = (0, 0);
    fn each<'a>(g: &'a G, out: &mut Vec<&'a G>) {
        match g {
            G::Collection(c) => c.iter().for_each(|g| each(g, out)),
            g => out.push(g),
        }
    }
    for f in feats {
        let Some(g) = &f.geom else {
            none += 1;
            continue;
        };
        let mut parts = Vec::new();
        each(g, &mut parts);
        for part in parts {
            match part {
                G::Point(p) => waypoints.push_str(&gpx_waypoint(f, p)),
                G::MultiPoint(ps) => ps.iter().for_each(|p| waypoints.push_str(&gpx_waypoint(f, p))),
                G::Line(l) => tracks.push_str(&gpx_track(f, &[l], false)),
                G::MultiLine(ls) => tracks.push_str(&gpx_track(f, &ls.iter().collect::<Vec<_>>(), true)),
                G::Polygon(rs) => {
                    rings += rs.len();
                    tracks.push_str(&gpx_track(f, &rs.iter().collect::<Vec<_>>(), true));
                }
                G::MultiPolygon(ps) => {
                    for rs in ps {
                        rings += rs.len();
                        tracks.push_str(&gpx_track(f, &rs.iter().collect::<Vec<_>>(), true));
                    }
                }
                G::Collection(_) => {}
            }
        }
    }
    let mut notes = Vec::new();
    if rings > 0 {
        notes.push(tf!("GPX has no polygons: {rings} outlines were written as tracks."));
    }
    if none > 0 {
        notes.push(tf!("{none} features with no geometry were left out."));
    }
    let s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<gpx version=\"1.1\" creator=\"Limoniter\" xmlns=\"http://www.topografix.com/GPX/1/1\" xmlns:gpx_style=\"http://www.topografix.com/GPX/gpx_style/0/2\" xmlns:gpxtpx=\"http://www.garmin.com/xmlschemas/TrackPointExtension/v1\">\n<metadata><name>{}</name></metadata>\n{waypoints}{tracks}</gpx>\n",
        esc(name)
    );
    (s, notes)
}

// ---------------------------------------------------------------------------------------------------------------
// TCX

pub fn read_tcx(src: &str) -> Result<Imported, String> {
    let doc = parse(src)?;
    let root = doc.root_element();
    if root.tag_name().name() != "TrainingCenterDatabase" {
        return Err(tr("That isn't TCX: its first element isn't TrainingCenterDatabase.").to_string());
    }
    let mut feats = Vec::new();
    // A lap or a course holds tracks; they become one line (or several) each.
    for holder in root.descendants().filter(|d| d.is_element() && matches!(d.tag_name().name(), "Lap" | "Course")) {
        let mut lines = Vec::new();
        let mut extras = Vec::new();
        for t in kids(holder, "Track") {
            let mut ex = Extras::default();
            let mut l = Vec::new();
            for tp in kids(t, "Trackpoint") {
                let Some(pos) = kid(tp, "Position") else { continue };
                let (Some(lat), Some(lon)) = (text(pos, "LatitudeDegrees").and_then(|v| v.parse::<f64>().ok()), text(pos, "LongitudeDegrees").and_then(|v| v.parse::<f64>().ok())) else { continue };
                l.push(P::xyz(lon, lat, text(tp, "AltitudeMeters").and_then(|v| v.parse().ok())));
                ex.times.push(text(tp, "Time").map_or(Value::Null, Value::String));
                ex.heart.push(kid(tp, "HeartRateBpm").and_then(|h| text(h, "Value")).and_then(|v| v.parse::<f64>().ok()).map_or(Value::Null, num));
                ex.cadence.push(text(tp, "Cadence").and_then(|v| v.parse::<f64>().ok()).map_or(Value::Null, num));
                ex.atemp.push(Value::Null);
            }
            if !l.is_empty() {
                lines.push(l);
                extras.push(ex);
            }
        }
        let mut points = Vec::new();
        for cp in kids(holder, "CoursePoint") {
            if let Some(pos) = kid(cp, "Position")
                && let (Some(lat), Some(lon)) = (text(pos, "LatitudeDegrees").and_then(|v| v.parse::<f64>().ok()), text(pos, "LongitudeDegrees").and_then(|v| v.parse::<f64>().ok()))
            {
                let mut f = Feat::new(G::Point(P::xyz(lon, lat, text(cp, "AltitudeMeters").and_then(|v| v.parse().ok()))));
                for (k, tag) in [("name", "Name"), ("time", "Time"), ("type", "PointType"), ("notes", "Notes")] {
                    if let Some(v) = text(cp, tag) {
                        put(&mut f.props, k, v);
                    }
                }
                points.push(f);
            }
        }
        let mut props = Map::new();
        let activity = holder.ancestors().find(|a| a.is_element() && a.tag_name().name() == "Activity");
        if holder.tag_name().name() == "Course" {
            if let Some(n) = text(holder, "Name") {
                put(&mut props, "name", n);
            }
        } else if let Some(a) = activity {
            if let Some(id) = text(a, "Id") {
                put(&mut props, "name", id);
            }
            if let Some(s) = a.attribute("Sport") {
                put(&mut props, "sport", s);
            }
            if let Some(start) = holder.attribute("StartTime") {
                put(&mut props, "lap_start", start);
            }
        }
        for (k, tag) in [("total_time_seconds", "TotalTimeSeconds"), ("distance_meters", "DistanceMeters"), ("calories", "Calories")] {
            if let Some(v) = text(holder, tag).and_then(|v| v.parse::<f64>().ok()) {
                put(&mut props, k, num(v));
            }
        }
        if !lines.is_empty() {
            if let Some(cp) = coord_props(&extras) {
                put(&mut props, "coordinateProperties", cp);
            }
            let geom = if lines.len() == 1 { G::Line(lines.remove(0)) } else { G::MultiLine(lines) };
            feats.push(Feat { geom: Some(geom), props, id: None });
        }
        feats.extend(points);
    }
    if feats.is_empty() {
        return Err(tr("There are no tracks with positions in that TCX.").to_string());
    }
    Ok(Imported::of(feats))
}

// ---------------------------------------------------------------------------------------------------------------
// OSM XML

/// Whether a closed way is an area: unless it's tagged as something that goes round, it is.
fn is_area(tags: &Map<String, Value>) -> bool {
    if tags.get("area").and_then(Value::as_str) == Some("yes") {
        return true;
    }
    if tags.get("area").and_then(Value::as_str) == Some("no") {
        return false;
    }
    !(tags.contains_key("highway") || tags.contains_key("barrier") || tags.contains_key("railway") || tags.get("waterway").is_some_and(|w| w != "riverbank") || tags.get("junction").is_some())
}

pub fn read_osm(src: &str) -> Result<Imported, String> {
    let doc = parse(src)?;
    let root = doc.root_element();
    if root.tag_name().name() != "osm" {
        return Err(tr("That isn't OSM XML: its first element isn't osm.").to_string());
    }
    let tags_of = |n: N<'_, '_>| -> Map<String, Value> {
        let mut m = Map::new();
        for t in kids(n, "tag") {
            if let (Some(k), Some(v)) = (t.attribute("k"), t.attribute("v")) {
                m.insert(k.to_string(), infer(v));
            }
        }
        m
    };
    let mut nodes: HashMap<i64, P> = HashMap::new();
    let mut feats = Vec::new();
    for n in kids(root, "node") {
        let (Some(id), Some(lat), Some(lon)) = (n.attribute("id").and_then(|v| v.parse::<i64>().ok()), n.attribute("lat").and_then(|v| v.parse::<f64>().ok()), n.attribute("lon").and_then(|v| v.parse::<f64>().ok())) else { continue };
        nodes.insert(id, P::new(lon, lat));
        let tags = tags_of(n);
        if !tags.is_empty() {
            feats.push(Feat { geom: Some(G::Point(P::new(lon, lat))), props: tags, id: Some(Value::String(format!("node/{id}"))) });
        }
    }
    let (mut relations, mut missing) = (0, 0);
    for w in kids(root, "way") {
        let tags = tags_of(w);
        let refs: Vec<Option<P>> = kids(w, "nd").iter().map(|nd| nd.attribute("ref").and_then(|r| r.parse::<i64>().ok()).and_then(|r| nodes.get(&r).copied())).collect();
        let line: Vec<P> = refs.iter().flatten().copied().collect();
        if line.len() < refs.len() {
            missing += 1;
        }
        if line.len() < 2 {
            continue;
        }
        let closed = line.len() >= 4 && line.first() == line.last();
        let geom = if closed && is_area(&tags) { G::Polygon(vec![line]) } else { G::Line(line) };
        let id = w.attribute("id").map(|i| Value::String(format!("way/{i}")));
        feats.push(Feat { geom: Some(geom), props: tags, id });
    }
    relations += kids(root, "relation").len();
    if feats.is_empty() {
        return Err(tr("There are no tagged nodes or ways in that OSM file.").to_string());
    }
    let mut out = Imported::of(feats);
    if relations > 0 {
        out.notes.push(tf!("{relations} relations (multipolygons, routes) were left out."));
    }
    if missing > 0 {
        out.notes.push(tf!("{missing} ways had nodes that are not in the file; those nodes were skipped."));
    }
    Ok(out)
}
