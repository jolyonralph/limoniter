//! What the map's mouse, keys and menus ask of the text, with no window: an `Action` and `apply`, which turns the
//! text and an action into the new text by way of `geo_edit` (and `geo_ops` for the operations). The window side
//! (`geo_draw`, `geo_host`) only collects actions and puts the result through the buffer.

use crate::geo_edit as ed;
use crate::geo_proj::Projection;
use crate::geo_ops::{self as ops, Boolean, Geom};
use crate::geojson::{Geo, Pos, Shape};
use crate::i18n::tr;

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Merge,
    /// A line cut at one of its vertices: the feature, the shape and the vertex.
    Split(usize, usize, usize),
    Explode,
    Simplify(f64),
    ConvexHull,
    Centroid,
    BoxPolygon,
    PolygonToLine,
    LineToPolygon,
    ToPoints,
    Reverse,
    Round(usize),
    Rotate(f64),
    /// Every polygon the line crosses cut along it (the line is the cut's positions).
    SplitPolygon(Vec<Pos>),
    Union,
    Intersection,
    Difference,
    /// Metres.
    Buffer(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Add(Vec<(Geom, Vec<(String, String)>)>),
    MoveVertex { feature: usize, shape: usize, ring: usize, index: usize, to: Pos },
    InsertVertex { feature: usize, shape: usize, ring: usize, after: usize, at: Pos },
    DeleteVertex { feature: usize, shape: usize, ring: usize, index: usize },
    /// By a distance in the world square (so the shape stays the same on the screen).
    Move { features: Vec<usize>, by: [f64; 2] },
    /// A line grown by a position at its start or its end (the feature, its shape and where the position goes).
    ExtendLine { feature: usize, shape: usize, at_start: bool, to: Pos },
    /// A vertex's third coordinate set (metres), or taken away.
    SetAltitude { feature: usize, shape: usize, ring: usize, index: usize, altitude: Option<f64> },
    Delete(Vec<usize>),
    Duplicate(Vec<usize>),
    AddHole { feature: usize, shape: usize, ring: Vec<Pos> },
    RemoveHole { feature: usize, shape: usize, ring: usize },
    Op(Op, Vec<usize>),
    /// Sets a property (a JSON literal) on these features.
    SetProp { features: Vec<usize>, key: String, literal: String },
    RemoveProp { features: Vec<usize>, key: String },
    RenameProp { features: Vec<usize>, key: String, to: String },
    /// Sets the feature's `id` (a JSON literal).
    SetId { feature: usize, literal: String },
    /// Puts this JSON text in place of the feature.
    ReplaceFeature { feature: usize, text: String },
}

/// What is selected once the change is made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum After {
    Keep,
    Clear,
    /// The last n features (the ones added).
    Last(usize),
    Features(Vec<usize>),
}

pub struct Applied {
    pub text: String,
    pub select: After,
}

fn got(text: String, select: After) -> Result<Applied, String> {
    Ok(Applied { text, select })
}

/// Moves a position by a distance in the world square.
pub fn shift(proj: Projection, p: Pos, by: [f64; 2]) -> Pos {
    let w = proj.world(p[0], p[1]);
    proj.lon_lat([w[0] + by[0], w[1] + by[1]])
}

fn chosen<'a>(geo: &'a Geo, which: &[usize]) -> Vec<&'a crate::geojson::Feature> {
    let mut v: Vec<usize> = which.iter().copied().filter(|i| *i < geo.features.len()).collect();
    v.sort_unstable();
    v.dedup();
    v.into_iter().map(|i| &geo.features[i]).collect()
}

fn starts(geo: &Geo, which: &[usize]) -> Vec<usize> {
    chosen(geo, which).iter().map(|f| f.span.bytes.start).collect()
}

fn prop_path(key: &str) -> Vec<String> {
    vec!["properties".to_string(), key.to_string()]
}

fn nothing() -> String {
    tr("There is nothing here this can be done to.").to_string()
}

/// Makes the action's change to the text, on the Earth's Web Mercator map.
#[cfg(test)]
pub fn apply(text: &str, geo: &Geo, action: &Action, places: usize) -> Result<Applied, String> {
    apply_in(text, geo, action, places, Projection::Mercator)
}

/// Makes the action's change to the text. `proj` is the map it was asked for on: moving and turning are done on the
/// map, so a shape keeps its look there.
pub fn apply_in(text: &str, geo: &Geo, action: &Action, places: usize, proj: Projection) -> Result<Applied, String> {
    // Buffers and other lengths are metres on the body the map is of.
    crate::geo_calc::set_radius(proj.body_radius());
    let feature = |i: usize| geo.features.get(i).ok_or_else(|| tr("That feature has changed; try again.").to_string());
    match action {
        Action::Add(items) => got(ed::append_features(text, items, places)?, After::Last(items.len())),
        Action::MoveVertex { feature: f, shape, ring, index, to } => got(ed::move_vertex(text, feature(*f)?, *shape, *ring, *index, *to, places)?, After::Keep),
        Action::InsertVertex { feature: f, shape, ring, after, at } => got(ed::insert_vertex(text, feature(*f)?, *shape, *ring, *after, *at, places)?, After::Keep),
        Action::DeleteVertex { feature: f, shape, ring, index } => got(ed::delete_vertex(text, feature(*f)?, *shape, *ring, *index)?, After::Keep),
        Action::Move { features, by } => {
            let by = *by;
            got(ed::transform_features(text, &chosen(geo, features), &move |p| shift(proj, p, by), places)?, After::Keep)
        }
        Action::Delete(which) => {
            let starts: Vec<usize> = chosen(geo, which).iter().map(|f| f.span.bytes.start).collect();
            if starts.is_empty() {
                return Err(nothing());
            }
            got(ed::delete_features(text, &starts)?, After::Clear)
        }
        Action::Duplicate(which) => {
            let fs = chosen(geo, which);
            let starts: Vec<usize> = fs.iter().map(|f| f.span.bytes.start).collect();
            if starts.is_empty() {
                return Err(nothing());
            }
            // The copies come right after their originals; select them.
            let mut order: Vec<usize> = which.iter().copied().filter(|i| *i < geo.features.len()).collect();
            order.sort_unstable();
            order.dedup();
            let copies = order.iter().enumerate().map(|(n, i)| i + n + 1).collect();
            got(ed::duplicate_features(text, &starts)?, After::Features(copies))
        }
        Action::AddHole { feature: f, shape, ring } => got(ed::add_hole(text, feature(*f)?, *shape, ring, places)?, After::Keep),
        Action::RemoveHole { feature: f, shape, ring } => got(ed::remove_ring(text, feature(*f)?, *shape, *ring)?, After::Keep),
        Action::ExtendLine { feature: f, shape, at_start, to } => got(ed::extend_line(text, feature(*f)?, *shape, *at_start, *to, places)?, After::Keep),
        Action::SetAltitude { feature: f, shape, ring, index, altitude } => got(ed::set_altitude(text, feature(*f)?, *shape, *ring, *index, *altitude)?, After::Keep),
        Action::Op(op, which) => operate(text, geo, op, which, places, proj),
        Action::SetProp { features, key, literal } => got(ed::set_member_many(text, &starts(geo, features), &prop_path(key), literal)?, After::Keep),
        Action::RemoveProp { features, key } => got(ed::remove_member_many(text, &starts(geo, features), &prop_path(key))?, After::Keep),
        Action::RenameProp { features, key, to } => got(ed::rename_member_many(text, &starts(geo, features), &prop_path(key), to)?, After::Keep),
        Action::SetId { feature: f, literal } => got(ed::set_member(text, feature(*f)?.span.bytes.start, &["id".to_string()], literal)?, After::Keep),
        Action::ReplaceFeature { feature: f, text: new } => got(ed::replace_feature_text(text, feature(*f)?.span.bytes.start, new)?, After::Keep),
    }
}

/// Changes each chosen feature's geometry by `f` (None leaves it); highest in the text first so places hold.
fn each(text: &str, geo: &Geo, which: &[usize], places: usize, f: &dyn Fn(&Geom) -> Option<Geom>) -> Result<Applied, String> {
    let mut text = text.to_string();
    let mut changed = false;
    for feat in chosen(geo, which).into_iter().rev() {
        let Some(new) = Geom::of(feat).and_then(|g| f(&g)) else { continue };
        text = ed::replace_geometry(&text, feat.span.bytes.start, &new, places)?;
        changed = true;
    }
    if !changed {
        return Err(nothing());
    }
    got(text, After::Keep)
}

/// The first chosen feature takes this geometry and the others are removed.
fn fold_into_first(text: &str, geo: &Geo, which: &[usize], new: &Geom, places: usize) -> Result<Applied, String> {
    let fs = chosen(geo, which);
    let first = fs.first().ok_or_else(nothing)?;
    let others: Vec<usize> = fs.iter().skip(1).map(|f| f.span.bytes.start).collect();
    let mut t = ed::delete_features(text, &others)?;
    t = ed::replace_geometry(&t, first.span.bytes.start, new, places)?;
    let index = geo.features.iter().position(|f| std::ptr::eq(f, *first)).unwrap_or(0);
    got(t, After::Features(vec![index]))
}

fn geoms_of(geo: &Geo, which: &[usize]) -> Vec<Geom> {
    chosen(geo, which).into_iter().filter_map(Geom::of).collect()
}

fn operate(text: &str, geo: &Geo, op: &Op, which: &[usize], places: usize, proj: Projection) -> Result<Applied, String> {
    match op {
        Op::Merge => {
            let merged = ops::merge(&geoms_of(geo, which)).ok_or_else(nothing)?;
            if chosen(geo, which).len() < 2 {
                return Err(tr("Select at least two features to merge.").to_string());
            }
            fold_into_first(text, geo, which, &merged, places)
        }
        Op::Union | Op::Intersection | Op::Difference => {
            let kind = match op {
                Op::Union => Boolean::Union,
                Op::Intersection => Boolean::Intersection,
                _ => Boolean::Difference,
            };
            let result = ops::boolean(kind, &geoms_of(geo, which))?;
            match result {
                Some(g) => fold_into_first(text, geo, which, &g, places),
                None => {
                    // Nothing is left: the features it was made from go.
                    let starts: Vec<usize> = chosen(geo, which).iter().map(|f| f.span.bytes.start).collect();
                    got(ed::delete_features(text, &starts)?, After::Clear)
                }
            }
        }
        Op::Split(f, shape, vertex) => {
            let feat = geo.features.get(*f).ok_or_else(nothing)?;
            let Some(Shape::Line(line)) = feat.shapes.get(*shape) else { return Err(tr("Only a line can be split at a vertex.").to_string()) };
            let (a, b) = ops::split_line(line, *vertex).ok_or_else(|| tr("Pick a vertex that isn't the first or last.").to_string())?;
            let start = feat.span.bytes.start;
            if feat.kind == "LineString" {
                got(ed::replace_feature_with(text, start, &[Geom::Line(a), Geom::Line(b)], places)?, After::Features(vec![*f, *f + 1]))
            } else {
                let mut lines: Vec<Vec<Pos>> = Vec::new();
                for (i, s) in feat.shapes.iter().enumerate() {
                    match s {
                        Shape::Line(l) if i == *shape => {
                            lines.push(a.clone());
                            lines.push(b.clone());
                        }
                        Shape::Line(l) => lines.push(l.clone()),
                        _ => {}
                    }
                }
                got(ed::replace_geometry(text, start, &Geom::MultiLine(lines), places)?, After::Keep)
            }
        }
        Op::Explode => {
            let mut t = text.to_string();
            let mut changed = false;
            for feat in chosen(geo, which).into_iter().rev() {
                let Some(g) = Geom::of(feat) else { continue };
                let parts = g.parts();
                if parts.len() < 2 {
                    continue;
                }
                t = ed::replace_feature_with(&t, feat.span.bytes.start, &parts, places)?;
                changed = true;
            }
            if !changed {
                return Err(tr("Nothing selected has several parts.").to_string());
            }
            got(t, After::Clear)
        }
        Op::Simplify(m) => each(text, geo, which, places, &|g| Some(ops::simplify(g, *m))),
        Op::PolygonToLine => each(text, geo, which, places, &ops::polygon_to_line),
        Op::LineToPolygon => each(text, geo, which, places, &ops::line_to_polygon),
        Op::ToPoints => each(text, geo, which, places, &ops::geometry_to_points),
        Op::Reverse => each(text, geo, which, places, &|g| Some(ops::reverse(g))),
        Op::Buffer(m) => {
            let m = *m;
            let out = each(text, geo, which, places, &|g| ops::buffer(g, m));
            // Features whose buffer is empty (a polygon shrunk away) are left as they were.
            out
        }
        Op::Round(n) => {
            let k = 10f64.powi(*n as i32);
            got(ed::transform_features(text, &chosen(geo, which), &move |p| [(p[0] * k).round() / k, (p[1] * k).round() / k], *n)?, After::Keep)
        }
        Op::Rotate(deg) => {
            let fs = chosen(geo, which);
            let all: Vec<Pos> = fs.iter().flat_map(|f| Geom::of(f).map(|g| g.positions()).unwrap_or_default()).collect();
            let g = Geom::MultiPoint(all);
            let b = g.bbox().ok_or_else(nothing)?;
            let c = proj.world((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
            let (s, co) = deg.to_radians().sin_cos();
            // Clockwise on the screen (y grows downwards in the world square).
            let rot = move |p: Pos| {
                let w = proj.world(p[0], p[1]);
                let (dx, dy) = (w[0] - c[0], w[1] - c[1]);
                proj.lon_lat([c[0] + dx * co - dy * s, c[1] + dx * s + dy * co])
            };
            got(ed::transform_features(text, &fs, &rot, places)?, After::Keep)
        }
        Op::SplitPolygon(cut) => {
            let mut text = text.to_string();
            let mut changed = false;
            let mut made = 0;
            // The last feature first, so the places of the others hold; each cut polygon becomes several features.
            for feat in chosen(geo, which).into_iter().rev() {
                let Some(g) = Geom::of(feat) else { continue };
                let Some(pieces) = ops::split_by_line(&g, cut) else { continue };
                text = if feat.kind == "Polygon" {
                    ed::replace_feature_with(&text, feat.span.bytes.start, &pieces, places)?
                } else {
                    ed::replace_geometry(&text, feat.span.bytes.start, &ops::join_polygons(&pieces), places)?
                };
                made += pieces.len();
                changed = true;
            }
            if !changed {
                return Err(tr("The line has to cross a selected polygon to cut it.").to_string());
            }
            let _ = made;
            got(text, After::Clear)
        }
        Op::ConvexHull => {
            let all: Vec<Pos> = geoms_of(geo, which).iter().flat_map(Geom::positions).collect();
            let hull = ops::convex_hull(&all).ok_or_else(|| tr("A hull needs three positions that aren't in a line.").to_string())?;
            got(ed::append_features(text, &[(Geom::Polygon(vec![hull]), Vec::new())], places)?, After::Last(1))
        }
        Op::BoxPolygon => {
            let g = Geom::MultiPoint(geoms_of(geo, which).iter().flat_map(Geom::positions).collect());
            let b = g.bbox().ok_or_else(nothing)?;
            got(ed::append_features(text, &[(ops::bbox_polygon(b), Vec::new())], places)?, After::Last(1))
        }
        Op::Centroid => {
            let items: Vec<(Geom, Vec<(String, String)>)> = geoms_of(geo, which).iter().filter_map(ops::centroid).map(|c| (Geom::Point(c), Vec::new())).collect();
            if items.is_empty() {
                return Err(nothing());
            }
            let n = items.len();
            got(ed::append_features(text, &items, places)?, After::Last(n))
        }
    }
}

#[cfg(test)]
#[path = "geo_actions_tests.rs"]
mod tests;
