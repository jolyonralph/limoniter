//! TopoJSON, both ways. Reading follows the spec: the transform (scale and translate), arcs delta-encoded, arcs used
//! backwards when their index is negative (`~i`), and every object of the topology. Writing puts one arc to each
//! line or ring (shared arcs aren't worked out) with no quantisation.

use crate::geo_formats::{Feat, G, Imported, P, num};
use crate::i18n::{tf, tr};
use serde_json::{Map, Value};

struct Topo {
    arcs: Vec<Vec<P>>,
    scale: [f64; 2],
    translate: [f64; 2],
    quantised: bool,
}

impl Topo {
    fn point(&self, v: &Value) -> Option<P> {
        let a = v.as_array()?;
        let (x, y) = (a.first()?.as_f64()?, a.get(1)?.as_f64()?);
        let z = a.get(2).and_then(Value::as_f64);
        Some(if self.quantised { P::xyz(round(x * self.scale[0] + self.translate[0]), round(y * self.scale[1] + self.translate[1]), z) } else { P::xyz(x, y, z) })
    }

    /// The positions of a chain of arcs joined end to start.
    fn chain(&self, indexes: &Value) -> Option<Vec<P>> {
        let mut out: Vec<P> = Vec::new();
        for i in indexes.as_array()? {
            let i = i.as_i64()?;
            let (index, backwards) = if i < 0 { ((!i) as usize, true) } else { (i as usize, false) };
            let arc = self.arcs.get(index)?;
            let mut pts: Vec<P> = arc.clone();
            if backwards {
                pts.reverse();
            }
            if !out.is_empty() && !pts.is_empty() {
                pts.remove(0);
            }
            out.extend(pts);
        }
        Some(out)
    }

    fn rings(&self, v: &Value) -> Option<Vec<Vec<P>>> {
        v.as_array()?.iter().map(|r| self.chain(r)).collect()
    }

    fn geometry(&self, v: &Value) -> Option<G> {
        let coords = v.get("coordinates");
        let arcs = v.get("arcs");
        Some(match v.get("type")?.as_str()? {
            "Point" => G::Point(self.point(coords?)?),
            "MultiPoint" => G::MultiPoint(coords?.as_array()?.iter().filter_map(|p| self.point(p)).collect()),
            "LineString" => G::Line(self.chain(arcs?)?),
            "MultiLineString" => G::MultiLine(self.rings(arcs?)?),
            "Polygon" => G::Polygon(self.rings(arcs?)?),
            "MultiPolygon" => G::MultiPolygon(arcs?.as_array()?.iter().filter_map(|p| self.rings(p)).collect()),
            "GeometryCollection" => G::Collection(v.get("geometries")?.as_array()?.iter().filter_map(|g| self.geometry(g)).collect()),
            _ => return None,
        })
    }
}

fn round(v: f64) -> f64 {
    (v * 1e9).round() / 1e9
}

/// Every geometry of an object as features: a collection's members each, anything else as one.
fn objects(t: &Topo, v: &Value, layer: Option<&str>, out: &mut Vec<Feat>) {
    if v.get("type").and_then(Value::as_str) == Some("GeometryCollection") {
        for g in v.get("geometries").and_then(Value::as_array).into_iter().flatten() {
            objects(t, g, layer, out);
        }
        return;
    }
    let mut f = Feat { geom: t.geometry(v), props: v.get("properties").and_then(Value::as_object).cloned().unwrap_or_default(), id: v.get("id").cloned() };
    if let Some(layer) = layer {
        f.props.insert("topojson_object".into(), layer.into());
    }
    out.push(f);
}

pub fn read(text: &str) -> Result<Imported, String> {
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{FEFF}')).map_err(|e| tf!("That isn't JSON: {e}"))?;
    if v.get("type").and_then(Value::as_str) != Some("Topology") {
        return Err(tr("That isn't TopoJSON: its type isn't Topology.").to_string());
    }
    let pair = |x: Option<&Value>| x.and_then(Value::as_array).and_then(|a| Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?]));
    let tr_ = v.get("transform");
    let (scale, translate) = (pair(tr_.and_then(|t| t.get("scale"))), pair(tr_.and_then(|t| t.get("translate"))));
    let quantised = scale.is_some();
    let (scale, translate) = (scale.unwrap_or([1.0, 1.0]), translate.unwrap_or([0.0, 0.0]));
    let mut topo = Topo { arcs: Vec::new(), scale, translate, quantised };
    for arc in v.get("arcs").and_then(Value::as_array).into_iter().flatten() {
        let mut pts = Vec::new();
        let (mut x, mut y) = (0.0, 0.0);
        for p in arc.as_array().into_iter().flatten() {
            let (Some(dx), Some(dy)) = (p.get(0).and_then(Value::as_f64), p.get(1).and_then(Value::as_f64)) else { continue };
            let z = p.get(2).and_then(Value::as_f64);
            if quantised {
                x += dx;
                y += dy;
                pts.push(P::xyz(round(x * scale[0] + translate[0]), round(y * scale[1] + translate[1]), z));
            } else {
                pts.push(P::xyz(dx, dy, z));
            }
        }
        topo.arcs.push(pts);
    }
    let objs = v.get("objects").and_then(Value::as_object).ok_or_else(|| tr("The TopoJSON has no objects.").to_string())?;
    let mut feats = Vec::new();
    for (name, obj) in objs {
        objects(&topo, obj, (objs.len() > 1).then_some(name.as_str()), &mut feats);
    }
    if feats.is_empty() {
        return Err(tr("The TopoJSON holds no geometry.").to_string());
    }
    let n = objs.len();
    let mut out = Imported::of(feats);
    out.notes.push(tf!("{n} objects read."));
    Ok(out)
}

struct Writer {
    arcs: Vec<Value>,
}

impl Writer {
    fn arc(&mut self, pts: &[P]) -> Value {
        self.arcs.push(Value::Array(pts.iter().map(|p| {
            let mut v = vec![num(p.x), num(p.y)];
            if let Some(z) = p.z {
                v.push(num(z));
            }
            Value::Array(v)
        }).collect()));
        Value::Array(vec![Value::from(self.arcs.len() as i64 - 1)])
    }

    fn geometry(&mut self, g: &G, m: &mut Map<String, Value>) {
        m.insert("type".into(), g.type_name().into());
        match g {
            G::Point(_) | G::MultiPoint(_) => {
                let j = g.to_json();
                m.insert("coordinates".into(), j.get("coordinates").cloned().unwrap_or(Value::Null));
            }
            G::Line(l) => {
                let a = self.arc(l);
                m.insert("arcs".into(), a);
            }
            G::MultiLine(ls) => {
                let a = Value::Array(ls.iter().map(|l| self.arc(l)).collect());
                m.insert("arcs".into(), a);
            }
            G::Polygon(rs) => {
                let a = Value::Array(rs.iter().map(|l| self.arc(l)).collect());
                m.insert("arcs".into(), a);
            }
            G::MultiPolygon(ps) => {
                let a = Value::Array(ps.iter().map(|rs| Value::Array(rs.iter().map(|l| self.arc(l)).collect())).collect());
                m.insert("arcs".into(), a);
            }
            G::Collection(parts) => {
                let gs = parts
                    .iter()
                    .map(|p| {
                        let mut mm = Map::new();
                        self.geometry(p, &mut mm);
                        Value::Object(mm)
                    })
                    .collect();
                m.insert("geometries".into(), Value::Array(gs));
            }
        }
    }
}

pub fn write(feats: &[Feat]) -> String {
    let mut w = Writer { arcs: Vec::new() };
    let mut geoms = Vec::new();
    for f in feats {
        let mut m = Map::new();
        match &f.geom {
            Some(g) => w.geometry(g, &mut m),
            None => {
                m.insert("type".into(), Value::Null);
            }
        }
        if let Some(id) = &f.id {
            m.insert("id".into(), id.clone());
        }
        if !f.props.is_empty() {
            m.insert("properties".into(), Value::Object(f.props.clone()));
        }
        geoms.push(Value::Object(m));
    }
    let mut collection = Map::new();
    collection.insert("type".into(), "GeometryCollection".into());
    collection.insert("geometries".into(), Value::Array(geoms));
    let mut objects = Map::new();
    objects.insert("features".into(), Value::Object(collection));
    let mut top = Map::new();
    top.insert("type".into(), "Topology".into());
    top.insert("objects".into(), Value::Object(objects));
    top.insert("arcs".into(), Value::Array(w.arcs));
    serde_json::to_string_pretty(&Value::Object(top)).unwrap_or_default() + "\n"
}
