//! Geometry for the GeoJSON editor, with no window: a `Geom` (any GeoJSON geometry, as numbers), how it is written
//! as GeoJSON text, and the operations on it (merge, split, explode, simplify, convex hull, centroid, bounding
//! box, polygon to line, line to polygon, geometry to points, reverse, round), and with the `geo` crate union,
//! intersection, difference and buffer. A buffer is worked out in a flat metric picture centred on the geometry
//! (azimuthal equidistant, so distances from the centre are exact and elsewhere the error grows with the square of
//! the distance from it: well under 1 percent for features some tens of kilometres across).

use crate::geo_calc;
use crate::geo_edit::fmt_num;
use crate::geojson::{Feature, Pos, Shape};

#[derive(Clone, Debug, PartialEq)]
pub enum Geom {
    Point(Pos),
    MultiPoint(Vec<Pos>),
    Line(Vec<Pos>),
    MultiLine(Vec<Vec<Pos>>),
    Polygon(Vec<Vec<Pos>>),
    MultiPolygon(Vec<Vec<Vec<Pos>>>),
    Collection(Vec<Geom>),
}

fn pos_json(p: Pos, places: usize) -> String {
    format!("[{}, {}]", fmt_num(p[0], places), fmt_num(p[1], places))
}

fn list_json(points: &[Pos], places: usize) -> String {
    format!("[{}]", points.iter().map(|p| pos_json(*p, places)).collect::<Vec<_>>().join(", "))
}

fn rings_json(rings: &[Vec<Pos>], places: usize) -> String {
    format!("[{}]", rings.iter().map(|r| list_json(r, places)).collect::<Vec<_>>().join(", "))
}

impl Geom {
    /// The geometry of a read feature (its parts put back together by the type it was written as).
    pub fn of(feature: &Feature) -> Option<Geom> {
        let points = || feature.shapes.iter().filter_map(|s| if let Shape::Point(p) = s { Some(*p) } else { None }).collect::<Vec<_>>();
        let lines = || feature.shapes.iter().filter_map(|s| if let Shape::Line(l) = s { Some(l.clone()) } else { None }).collect::<Vec<_>>();
        let polys = || feature.shapes.iter().filter_map(|s| if let Shape::Polygon(p) = s { Some(p.clone()) } else { None }).collect::<Vec<_>>();
        if feature.shapes.is_empty() {
            return None;
        }
        Some(match feature.kind.as_str() {
            "Point" => Geom::Point(*points().first()?),
            "MultiPoint" => Geom::MultiPoint(points()),
            "LineString" => Geom::Line(lines().into_iter().next()?),
            "MultiLineString" => Geom::MultiLine(lines()),
            "Polygon" => Geom::Polygon(polys().into_iter().next()?),
            "MultiPolygon" => Geom::MultiPolygon(polys()),
            _ => {
                let mut parts: Vec<Geom> = feature.shapes.iter().map(Geom::of_shape).collect();
                if parts.len() == 1 {
                    return parts.pop();
                }
                Geom::Collection(parts)
            }
        })
    }

    pub fn of_shape(shape: &Shape) -> Geom {
        match shape {
            Shape::Point(p) => Geom::Point(*p),
            Shape::Line(l) => Geom::Line(l.clone()),
            Shape::Polygon(p) => Geom::Polygon(p.clone()),
        }
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Geom::Point(_) => "Point",
            Geom::MultiPoint(_) => "MultiPoint",
            Geom::Line(_) => "LineString",
            Geom::MultiLine(_) => "MultiLineString",
            Geom::Polygon(_) => "Polygon",
            Geom::MultiPolygon(_) => "MultiPolygon",
            Geom::Collection(_) => "GeometryCollection",
        }
    }

    /// As GeoJSON text on one line, numbers with at most `places` decimals.
    pub fn to_json(&self, places: usize) -> String {
        let coords = match self {
            Geom::Point(p) => pos_json(*p, places),
            Geom::MultiPoint(l) | Geom::Line(l) => list_json(l, places),
            Geom::MultiLine(ls) | Geom::Polygon(ls) => rings_json(ls, places),
            Geom::MultiPolygon(ps) => format!("[{}]", ps.iter().map(|p| rings_json(p, places)).collect::<Vec<_>>().join(", ")),
            Geom::Collection(parts) => {
                return format!("{{\"type\": \"GeometryCollection\", \"geometries\": [{}]}}", parts.iter().map(|g| g.to_json(places)).collect::<Vec<_>>().join(", "));
            }
        };
        format!("{{\"type\": \"{}\", \"coordinates\": {coords}}}", self.type_name())
    }

    /// Every position, in order.
    pub fn positions(&self) -> Vec<Pos> {
        match self {
            Geom::Point(p) => vec![*p],
            Geom::MultiPoint(l) | Geom::Line(l) => l.clone(),
            Geom::MultiLine(ls) | Geom::Polygon(ls) => ls.iter().flatten().copied().collect(),
            Geom::MultiPolygon(ps) => ps.iter().flatten().flatten().copied().collect(),
            Geom::Collection(parts) => parts.iter().flat_map(Geom::positions).collect(),
        }
    }

    /// The same shape with each position changed.
    #[cfg(test)]
    pub fn map(&self, f: &dyn Fn(Pos) -> Pos) -> Geom {
        let line = |l: &Vec<Pos>| l.iter().map(|p| f(*p)).collect::<Vec<_>>();
        match self {
            Geom::Point(p) => Geom::Point(f(*p)),
            Geom::MultiPoint(l) => Geom::MultiPoint(line(l)),
            Geom::Line(l) => Geom::Line(line(l)),
            Geom::MultiLine(ls) => Geom::MultiLine(ls.iter().map(line).collect()),
            Geom::Polygon(ls) => Geom::Polygon(ls.iter().map(line).collect()),
            Geom::MultiPolygon(ps) => Geom::MultiPolygon(ps.iter().map(|p| p.iter().map(line).collect()).collect()),
            Geom::Collection(parts) => Geom::Collection(parts.iter().map(|g| g.map(f)).collect()),
        }
    }

    /// The simple parts: a Multi* geometry's items, a collection's members flattened; a simple one is itself.
    pub fn parts(&self) -> Vec<Geom> {
        match self {
            Geom::MultiPoint(l) => l.iter().map(|p| Geom::Point(*p)).collect(),
            Geom::MultiLine(ls) => ls.iter().map(|l| Geom::Line(l.clone())).collect(),
            Geom::MultiPolygon(ps) => ps.iter().map(|p| Geom::Polygon(p.clone())).collect(),
            Geom::Collection(parts) => parts.iter().flat_map(Geom::parts).collect(),
            other => vec![other.clone()],
        }
    }

    /// (west, south, east, north).
    pub fn bbox(&self) -> Option<[f64; 4]> {
        let ps = self.positions();
        let first = ps.first()?;
        let mut b = [first[0], first[1], first[0], first[1]];
        for p in &ps {
            b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
        }
        Some(b)
    }
}

/// Puts simple parts back together: all points, lines or polygons make the Multi* of that kind (one stays simple);
/// a mixture makes a collection.
pub fn merge(parts: &[Geom]) -> Option<Geom> {
    let simple: Vec<Geom> = parts.iter().flat_map(Geom::parts).collect();
    match simple.len() {
        0 => return None,
        1 => return simple.into_iter().next(),
        _ => {}
    }
    if simple.iter().all(|g| matches!(g, Geom::Point(_))) {
        return Some(Geom::MultiPoint(simple.iter().flat_map(Geom::positions).collect()));
    }
    if simple.iter().all(|g| matches!(g, Geom::Line(_))) {
        return Some(Geom::MultiLine(simple.into_iter().filter_map(|g| if let Geom::Line(l) = g { Some(l) } else { None }).collect()));
    }
    if simple.iter().all(|g| matches!(g, Geom::Polygon(_))) {
        return Some(Geom::MultiPolygon(simple.into_iter().filter_map(|g| if let Geom::Polygon(p) = g { Some(p) } else { None }).collect()));
    }
    Some(Geom::Collection(simple))
}

/// A line cut at one of its vertices (not the first or last): the two lines that share it.
pub fn split_line(line: &[Pos], at: usize) -> Option<(Vec<Pos>, Vec<Pos>)> {
    if at == 0 || at + 1 >= line.len() {
        return None;
    }
    Some((line[..=at].to_vec(), line[at..].to_vec()))
}

/// Douglas-Peucker with a tolerance in metres (longitudes squeezed by the cosine of the latitude first, so the
/// tolerance means the same east-west as north-south).
pub fn simplify(g: &Geom, tolerance_m: f64) -> Geom {
    let mid = g.bbox().map_or(0.0, |b| (b[1] + b[3]) / 2.0);
    let k = mid.to_radians().cos().max(0.01);
    let tol = tolerance_m / 111_320.0;
    let thin = |l: &[Pos]| -> Vec<Pos> {
        let flat: Vec<[f64; 2]> = l.iter().map(|p| [p[0] * k, p[1]]).collect();
        let kept = crate::geo_math::simplify(&flat, tol);
        // Back to the file's own positions: the kept ones are a subset, found in order.
        let mut out = Vec::new();
        let mut i = 0;
        for q in &kept {
            while i < l.len() && [l[i][0] * k, l[i][1]] != *q {
                i += 1;
            }
            if i < l.len() {
                out.push(l[i]);
                i += 1;
            }
        }
        out
    };
    let ring = |r: &Vec<Pos>| -> Vec<Pos> {
        let open = &r[..r.len().saturating_sub(1)];
        let mut out = thin(&r[..]);
        if out.len() < 4 {
            // Too little left to be a ring: keep it as it was, with at least three corners.
            out = if open.len() >= 3 { r.clone() } else { out };
        }
        out
    };
    match g {
        Geom::Line(l) => Geom::Line(thin(l)),
        Geom::MultiLine(ls) => Geom::MultiLine(ls.iter().map(|l| thin(l)).collect()),
        Geom::Polygon(rs) => Geom::Polygon(rs.iter().map(ring).collect()),
        Geom::MultiPolygon(ps) => Geom::MultiPolygon(ps.iter().map(|p| p.iter().map(ring).collect()).collect()),
        Geom::Collection(parts) => Geom::Collection(parts.iter().map(|p| simplify(p, tolerance_m)).collect()),
        other => other.clone(),
    }
}

fn cross(o: Pos, a: Pos, b: Pos) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

/// The convex hull of some positions as a closed ring, counterclockwise (Andrew's monotone chain). None for fewer
/// than three distinct positions or when they are all on one line.
pub fn convex_hull(points: &[Pos]) -> Option<Vec<Pos>> {
    let mut p: Vec<Pos> = points.to_vec();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup();
    if p.len() < 3 {
        return None;
    }
    let mut hull: Vec<Pos> = Vec::new();
    for pass in 0..2 {
        let start = hull.len();
        let iter: Vec<Pos> = if pass == 0 { p.clone() } else { p.iter().rev().copied().collect() };
        for q in iter {
            while hull.len() >= start + 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], q) <= 0.0 {
                hull.pop();
            }
            hull.push(q);
        }
        hull.pop();
    }
    if hull.len() < 3 {
        return None;
    }
    hull.push(hull[0]);
    Some(hull)
}

/// The centre of a geometry: the mean of points, the length-weighted middle of lines, the area-weighted centre of
/// polygons (planar, in degrees, which is right for features of ordinary size).
pub fn centroid(g: &Geom) -> Option<Pos> {
    let parts = g.parts();
    let polys: Vec<&Vec<Vec<Pos>>> = parts.iter().filter_map(|p| if let Geom::Polygon(r) = p { Some(r) } else { None }).collect();
    if !polys.is_empty() {
        let (mut ax, mut ay, mut a_sum) = (0.0, 0.0, 0.0);
        for rings in polys {
            for (i, ring) in rings.iter().enumerate() {
                let sign = if i == 0 { 1.0 } else { -1.0 };
                let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
                for w in ring.windows(2) {
                    let f = w[0][0] * w[1][1] - w[1][0] * w[0][1];
                    a += f;
                    cx += (w[0][0] + w[1][0]) * f;
                    cy += (w[0][1] + w[1][1]) * f;
                }
                if a.abs() > 1e-18 {
                    let (area, x, y) = (a / 2.0, cx / (6.0 * (a / 2.0)), cy / (6.0 * (a / 2.0)));
                    // Hole or not, an area counts positive and the sign says in or out.
                    let w = area.abs() * sign;
                    ax += x * w;
                    ay += y * w;
                    a_sum += w;
                }
            }
        }
        if a_sum.abs() > 1e-18 {
            return Some([ax / a_sum, ay / a_sum]);
        }
    }
    let lines: Vec<&Vec<Pos>> = parts.iter().filter_map(|p| if let Geom::Line(l) = p { Some(l) } else { None }).collect();
    if !lines.is_empty() {
        let (mut x, mut y, mut total) = (0.0, 0.0, 0.0);
        for l in lines {
            for w in l.windows(2) {
                let len = ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt();
                x += (w[0][0] + w[1][0]) / 2.0 * len;
                y += (w[0][1] + w[1][1]) / 2.0 * len;
                total += len;
            }
        }
        if total > 0.0 {
            return Some([x / total, y / total]);
        }
    }
    let all = g.positions();
    if all.is_empty() {
        return None;
    }
    let n = all.len() as f64;
    Some([all.iter().map(|p| p[0]).sum::<f64>() / n, all.iter().map(|p| p[1]).sum::<f64>() / n])
}

/// The rectangle round a box, as a polygon.
pub fn bbox_polygon(b: [f64; 4]) -> Geom {
    Geom::Polygon(vec![geo_calc::rectangle_ring([b[0], b[1]], [b[2], b[3]])])
}

/// A polygon's rings as lines.
pub fn polygon_to_line(g: &Geom) -> Option<Geom> {
    match g {
        Geom::Polygon(rings) if rings.len() == 1 => Some(Geom::Line(rings[0].clone())),
        Geom::Polygon(rings) => Some(Geom::MultiLine(rings.clone())),
        Geom::MultiPolygon(ps) => Some(Geom::MultiLine(ps.iter().flatten().cloned().collect())),
        _ => None,
    }
}

/// A line as a polygon (closed if it wasn't); needs three distinct positions.
pub fn line_to_polygon(g: &Geom) -> Option<Geom> {
    let ring = |l: &Vec<Pos>| -> Option<Vec<Pos>> {
        let mut r = l.clone();
        if r.first() != r.last() {
            r.push(r[0]);
        }
        (r.len() >= 4).then_some(r)
    };
    match g {
        Geom::Line(l) => Some(Geom::Polygon(vec![ring(l)?])),
        Geom::MultiLine(ls) => {
            let rings: Vec<Vec<Pos>> = ls.iter().filter_map(ring).collect();
            match rings.len() {
                0 => None,
                1 => Some(Geom::Polygon(rings)),
                _ => Some(Geom::MultiPolygon(rings.into_iter().map(|r| vec![r]).collect())),
            }
        }
        _ => None,
    }
}

/// Every vertex as a point (a polygon's closing position isn't repeated).
pub fn geometry_to_points(g: &Geom) -> Option<Geom> {
    let mut out: Vec<Pos> = Vec::new();
    for part in g.parts() {
        match part {
            Geom::Polygon(rings) => {
                for r in rings {
                    out.extend_from_slice(&r[..r.len().saturating_sub(1)]);
                }
            }
            other => out.extend(other.positions()),
        }
    }
    match out.len() {
        0 => None,
        1 => Some(Geom::Point(out[0])),
        _ => Some(Geom::MultiPoint(out)),
    }
}

/// The same geometry traced the other way round.
pub fn reverse(g: &Geom) -> Geom {
    let rev = |l: &Vec<Pos>| l.iter().rev().copied().collect::<Vec<_>>();
    match g {
        Geom::Line(l) => Geom::Line(rev(l)),
        Geom::MultiLine(ls) => Geom::MultiLine(ls.iter().map(rev).collect()),
        Geom::Polygon(rs) => Geom::Polygon(rs.iter().map(rev).collect()),
        Geom::MultiPolygon(ps) => Geom::MultiPolygon(ps.iter().map(|p| p.iter().map(rev).collect()).collect()),
        Geom::Collection(parts) => Geom::Collection(parts.iter().map(reverse).collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
/// Numbers cut to this many decimal places.
pub fn round_to(g: &Geom, places: usize) -> Geom {
    let k = 10f64.powi(places as i32);
    g.map(&|p| [(p[0] * k).round() / k, (p[1] * k).round() / k])
}

// ---------- The `geo` crate: boolean operations and buffer ----------

fn geo_ring(r: &[Pos]) -> geo::LineString<f64> {
    geo::LineString::from(r.iter().map(|p| (p[0], p[1])).collect::<Vec<_>>())
}

fn geo_polygon(rings: &[Vec<Pos>]) -> Option<geo::Polygon<f64>> {
    let (outer, holes) = rings.split_first()?;
    Some(geo::Polygon::new(geo_ring(outer), holes.iter().map(|h| geo_ring(h)).collect()))
}

/// The polygons of a geometry as a `geo` MultiPolygon; None if it has none.
fn polygons_of(g: &Geom) -> Option<geo::MultiPolygon<f64>> {
    let polys: Vec<geo::Polygon<f64>> = g.parts().iter().filter_map(|p| if let Geom::Polygon(r) = p { geo_polygon(r) } else { None }).collect();
    (!polys.is_empty()).then(|| geo::MultiPolygon::new(polys))
}

fn ring_of(l: &geo::LineString<f64>) -> Vec<Pos> {
    let mut r: Vec<Pos> = l.coords().map(|c| [c.x, c.y]).collect();
    if r.first() != r.last() && !r.is_empty() {
        r.push(r[0]);
    }
    r
}

fn from_multipolygon(mp: &geo::MultiPolygon<f64>) -> Option<Geom> {
    let mut polys: Vec<Vec<Vec<Pos>>> = mp
        .0
        .iter()
        .filter(|p| p.exterior().0.len() >= 4)
        .map(|p| std::iter::once(ring_of(p.exterior())).chain(p.interiors().iter().map(ring_of)).collect())
        .collect();
    match polys.len() {
        0 => None,
        1 => Some(Geom::Polygon(polys.remove(0))),
        _ => Some(Geom::MultiPolygon(polys)),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Boolean {
    Union,
    Intersection,
    Difference,
}

/// Union, intersection or difference of polygon geometries: the first minus the rest, or all of them together or
/// common to all. None if the result is empty; an Err message if something isn't a polygon.
pub fn boolean(op: Boolean, geoms: &[Geom]) -> Result<Option<Geom>, String> {
    use geo::BooleanOps;
    let mut it = geoms.iter();
    let first = it.next().and_then(polygons_of).ok_or_else(|| crate::i18n::tr("This needs polygons.").to_string())?;
    let mut acc = first;
    let mut seen = 1;
    for g in it {
        let next = polygons_of(g).ok_or_else(|| crate::i18n::tr("This needs polygons.").to_string())?;
        acc = match op {
            Boolean::Union => acc.union(&next),
            Boolean::Intersection => acc.intersection(&next),
            Boolean::Difference => acc.difference(&next),
        };
        seen += 1;
    }
    if seen < 2 {
        return Err(crate::i18n::tr("Select at least two polygons.").to_string());
    }
    Ok(from_multipolygon(&acc))
}

// ---------- Cutting a polygon along a line ----------

/// Where a ray from `from` (inside the box) towards `dir` leaves the box (west, south, east, north).
fn leaves(from: Pos, dir: [f64; 2], b: [f64; 4]) -> Pos {
    let mut t = f64::INFINITY;
    for (d, at, lo, hi) in [(dir[0], from[0], b[0], b[2]), (dir[1], from[1], b[1], b[3])] {
        if d > 0.0 {
            t = t.min((hi - at) / d);
        } else if d < 0.0 {
            t = t.min((lo - at) / d);
        }
    }
    [from[0] + dir[0] * t, from[1] + dir[1] * t]
}

/// How far round the box's edge a point on it is, going the other way to the clock from its bottom left corner.
fn along_edge(p: Pos, b: [f64; 4]) -> f64 {
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let eps = 1e-9 * (w + h);
    if (p[1] - b[1]).abs() < eps {
        p[0] - b[0]
    } else if (p[0] - b[2]).abs() < eps {
        w + (p[1] - b[1])
    } else if (p[1] - b[3]).abs() < eps {
        w + h + (b[2] - p[0])
    } else {
        2.0 * w + h + (b[3] - p[1])
    }
}

/// The corners of the box met going round from one edge place to another.
fn corners_between(from: f64, to: f64, b: [f64; 4]) -> Vec<Pos> {
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let total = 2.0 * (w + h);
    let corners = [(0.0, [b[0], b[1]]), (w, [b[2], b[1]]), (w + h, [b[2], b[3]]), (2.0 * w + h, [b[0], b[3]])];
    let span = (to - from).rem_euclid(total);
    let mut found: Vec<(f64, Pos)> = corners.iter().filter_map(|(t, c)| {
        let d = (t - from).rem_euclid(total);
        (d > 1e-12 && d < span - 1e-12).then_some((d, *c))
    }).collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, c)| c).collect()
}

/// The two halves of the plane either side of a line, as polygons (each big enough to hold `around`). The line is
/// carried on in a straight line at each end until it leaves the box. None for a line with no length.
fn halves(cut: &[Pos], around: [f64; 4]) -> Option<(Vec<Pos>, Vec<Pos>)> {
    let mut path: Vec<Pos> = Vec::new();
    for p in cut {
        if path.last().is_none_or(|l| (l[0] - p[0]).abs() > 1e-15 || (l[1] - p[1]).abs() > 1e-15) {
            path.push(*p);
        }
    }
    if path.len() < 2 {
        return None;
    }
    let mut b = around;
    for p in &path {
        b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
    }
    let pad = ((b[2] - b[0]) + (b[3] - b[1])).max(1e-6) * 0.25;
    let b = [b[0] - pad, b[1] - pad, b[2] + pad, b[3] + pad];
    let (first, second) = (path[0], path[1]);
    let (last, before) = (path[path.len() - 1], path[path.len() - 2]);
    let a = leaves(first, [first[0] - second[0], first[1] - second[1]], b);
    let z = leaves(last, [last[0] - before[0], last[1] - before[1]], b);
    let mut line = vec![a];
    line.extend(path.iter().copied());
    line.push(z);
    let (ta, tz) = (along_edge(a, b), along_edge(z, b));
    // The left of the line: along it, then round the box from where it ends back to where it starts.
    let mut left = line.clone();
    left.extend(corners_between(tz, ta, b));
    left.push(a);
    let mut right: Vec<Pos> = line.iter().rev().copied().collect();
    right.extend(corners_between(ta, tz, b));
    right.push(z);
    Some((left, right))
}

/// The polygons of a geometry cut along a line (positions in order; it should not cross itself). Each polygon the line
/// crosses becomes two or more, each with its own holes; the rest are left as they were. None if nothing is cut.
pub fn split_by_line(g: &Geom, cut: &[Pos]) -> Option<Vec<Geom>> {
    use geo::BooleanOps;
    let mut out: Vec<Geom> = Vec::new();
    let mut cut_any = false;
    for part in g.parts() {
        let Geom::Polygon(rings) = &part else { continue };
        let (Some(poly), Some(bbox)) = (geo_polygon(rings), part.bbox()) else { continue };
        let (left, right) = halves(cut, bbox)?;
        let mut pieces: Vec<Geom> = Vec::new();
        for side in [left, right] {
            let region = geo::MultiPolygon::new(vec![geo::Polygon::new(geo_ring(&side), Vec::new())]);
            let inside = geo::MultiPolygon::new(vec![poly.clone()]).intersection(&region);
            for p in inside.0.iter().filter(|p| p.exterior().0.len() >= 4) {
                pieces.push(Geom::Polygon(std::iter::once(ring_of(p.exterior())).chain(p.interiors().iter().map(ring_of)).collect()));
            }
        }
        if pieces.len() >= 2 {
            cut_any = true;
            out.extend(pieces);
        } else {
            out.push(part.clone());
        }
    }
    cut_any.then_some(out)
}

/// Polygons as one geometry: a lone one stays a Polygon.
pub fn join_polygons(pieces: &[Geom]) -> Geom {
    let mut polys: Vec<Vec<Vec<Pos>>> = pieces.iter().filter_map(|g| if let Geom::Polygon(r) = g { Some(r.clone()) } else { None }).collect();
    if polys.len() == 1 { Geom::Polygon(polys.remove(0)) } else { Geom::MultiPolygon(polys) }
}


/// Azimuthal equidistant projection about `c`: (lon, lat) to metres east and north.
fn flat(c: Pos, p: Pos) -> [f64; 2] {
    let r = geo_calc::radius();
    let (p0, l0, p1, l1) = (c[1].to_radians(), c[0].to_radians(), p[1].to_radians(), p[0].to_radians());
    let dl = l1 - l0;
    let cos_c = (p0.sin() * p1.sin() + p0.cos() * p1.cos() * dl.cos()).clamp(-1.0, 1.0);
    let ang = cos_c.acos();
    let k = if ang.abs() < 1e-12 { 1.0 } else { ang / ang.sin() };
    [r * k * p1.cos() * dl.sin(), r * k * (p0.cos() * p1.sin() - p0.sin() * p1.cos() * dl.cos())]
}

/// The way back from `flat`.
fn unflat(c: Pos, xy: [f64; 2]) -> Pos {
    let (p0, l0) = (c[1].to_radians(), c[0].to_radians());
    let rho = (xy[0] * xy[0] + xy[1] * xy[1]).sqrt();
    if rho < 1e-9 {
        return c;
    }
    let ang = rho / geo_calc::radius();
    let lat = (ang.cos() * p0.sin() + xy[1] * ang.sin() * p0.cos() / rho).clamp(-1.0, 1.0).asin();
    let lon = l0 + (xy[0] * ang.sin()).atan2(rho * p0.cos() * ang.cos() - xy[1] * p0.sin() * ang.sin());
    [lon.to_degrees(), lat.to_degrees()]
}

/// The area within `metres` of a geometry (a negative distance shrinks polygons). Round joins and caps.
pub fn buffer(g: &Geom, metres: f64) -> Option<Geom> {
    use geo::Buffer;
    let c = g.bbox().map(|b| [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0])?;
    let to = |p: &Pos| geo::coord! { x: flat(c, *p)[0], y: flat(c, *p)[1] };
    let ls = |l: &[Pos]| geo::LineString::new(l.iter().map(to).collect());
    let mut out: Vec<geo::MultiPolygon<f64>> = Vec::new();
    for part in g.parts() {
        out.push(match part {
            Geom::Point(p) => geo::Point::new(flat(c, p)[0], flat(c, p)[1]).buffer(metres),
            Geom::Line(l) => ls(&l).buffer(metres),
            Geom::Polygon(rings) => {
                let (outer, holes) = rings.split_first()?;
                geo::Polygon::new(ls(outer), holes.iter().map(|h| ls(h)).collect()).buffer(metres)
            }
            _ => continue,
        });
    }
    let mut all = out.into_iter();
    let mut acc = all.next()?;
    {
        use geo::BooleanOps;
        for next in all {
            acc = acc.union(&next);
        }
    }
    let back = geo::MultiPolygon::new(
        acc.0
            .iter()
            .map(|p| {
                let ring = |l: &geo::LineString<f64>| geo::LineString::from(l.coords().map(|k| { let q = unflat(c, [k.x, k.y]); (q[0], q[1]) }).collect::<Vec<_>>());
                geo::Polygon::new(ring(p.exterior()), p.interiors().iter().map(ring).collect())
            })
            .collect(),
    );
    from_multipolygon(&back)
}

/// A geometry's length in metres (lines and polygon outlines) and its area in square metres.
pub fn measure(g: &Geom) -> (f64, f64) {
    let (mut length, mut area) = (0.0, 0.0);
    for part in g.parts() {
        match part {
            Geom::Line(l) => length += geo_calc::length_m(&l),
            Geom::Polygon(rings) => {
                length += rings.iter().map(|r| geo_calc::length_m(r)).sum::<f64>();
                area += geo_calc::polygon_area_m2(&rings);
            }
            _ => {}
        }
    }
    (length, area)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> Vec<Pos> {
        vec![[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0], [0.0, 0.0]]
    }

    #[test]
    fn json_is_written_and_read_back_by_the_reader() {
        let g = Geom::Polygon(vec![square()]);
        let text = format!("{{\"type\":\"Feature\",\"properties\":{{}},\"geometry\":{}}}", g.to_json(6));
        let geo = crate::geojson::parse(&text);
        assert_eq!(Geom::of(&geo.features[0]), Some(g));
        for g in [Geom::Point([1.5, 2.25]), Geom::MultiPoint(vec![[1.0, 2.0], [3.0, 4.0]]), Geom::Line(vec![[1.0, 2.0], [3.0, 4.0]]), Geom::MultiLine(vec![vec![[1.0, 2.0], [3.0, 4.0]], vec![[5.0, 6.0], [7.0, 8.0]]]), Geom::MultiPolygon(vec![vec![square()], vec![square()]]), Geom::Collection(vec![Geom::Point([1.0, 1.0]), Geom::Line(vec![[0.0, 0.0], [1.0, 1.0]])])] {
            let text = format!("{{\"type\":\"Feature\",\"properties\":{{}},\"geometry\":{}}}", g.to_json(6));
            let geo = crate::geojson::parse(&text);
            assert!(geo.problems.is_empty(), "{text}");
            assert_eq!(Geom::of(&geo.features[0]), Some(g.clone()), "{text}");
        }
    }

    #[test]
    fn merge_makes_the_multi_of_a_kind_or_a_collection() {
        assert_eq!(merge(&[Geom::Point([1.0, 1.0]), Geom::Point([2.0, 2.0])]), Some(Geom::MultiPoint(vec![[1.0, 1.0], [2.0, 2.0]])));
        let l = Geom::Line(vec![[0.0, 0.0], [1.0, 1.0]]);
        assert!(matches!(merge(&[l.clone(), l.clone()]), Some(Geom::MultiLine(v)) if v.len() == 2));
        assert!(matches!(merge(&[l.clone(), Geom::Point([1.0, 1.0])]), Some(Geom::Collection(v)) if v.len() == 2));
        assert!(matches!(merge(&[Geom::Polygon(vec![square()]), Geom::MultiPolygon(vec![vec![square()]])]), Some(Geom::MultiPolygon(v)) if v.len() == 2));
        assert_eq!(merge(std::slice::from_ref(&l)), Some(l));
        assert_eq!(merge(&[]), None);
    }

    #[test]
    fn a_line_splits_at_an_inner_vertex_only() {
        let l = vec![[0.0, 0.0], [1.0, 0.0], [2.0, 1.0], [3.0, 1.0]];
        let (a, b) = split_line(&l, 2).unwrap();
        assert_eq!(a, vec![[0.0, 0.0], [1.0, 0.0], [2.0, 1.0]]);
        assert_eq!(b, vec![[2.0, 1.0], [3.0, 1.0]]);
        assert!(split_line(&l, 0).is_none() && split_line(&l, 3).is_none());
    }

    #[test]
    fn simplify_drops_what_is_within_tolerance_and_keeps_ends() {
        let line: Vec<Pos> = (0..=100).map(|i| [f64::from(i) * 0.001, 0.0001 * f64::from(i % 2)]).collect();
        let Geom::Line(out) = simplify(&Geom::Line(line.clone()), 50.0) else { panic!() };
        assert_eq!(out.first(), line.first());
        assert_eq!(out.last(), line.last());
        assert!(out.len() < 10, "{}", out.len());
        let Geom::Line(same) = simplify(&Geom::Line(line.clone()), 0.1) else { panic!() };
        assert_eq!(same.len(), line.len());
        // A ring stays a ring.
        let Geom::Polygon(r) = simplify(&Geom::Polygon(vec![square()]), 1e9) else { panic!() };
        assert!(r[0].len() >= 4);
        assert_eq!(r[0].first(), r[0].last());
    }

    #[test]
    fn the_hull_has_the_outer_corners_counterclockwise() {
        let pts = vec![[0.0, 0.0], [2.0, 0.0], [1.0, 1.0], [2.0, 2.0], [0.0, 2.0], [1.0, 0.5]];
        let h = convex_hull(&pts).unwrap();
        assert_eq!(h.len(), 5);
        assert_eq!(h[0], h[4]);
        assert!(!h.contains(&[1.0, 1.0]));
        let area: f64 = h.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum::<f64>() / 2.0;
        assert!((area - 4.0).abs() < 1e-9, "counterclockwise, area 4: {area}");
        assert!(convex_hull(&[[0.0, 0.0], [1.0, 1.0], [2.0, 2.0]]).is_none());
        assert!(convex_hull(&[[0.0, 0.0], [1.0, 1.0]]).is_none());
    }

    #[test]
    fn centroids() {
        assert_eq!(centroid(&Geom::Polygon(vec![square()])), Some([1.0, 1.0]));
        let c = centroid(&Geom::Line(vec![[0.0, 0.0], [4.0, 0.0]])).unwrap();
        assert!((c[0] - 2.0).abs() < 1e-9 && c[1].abs() < 1e-9);
        assert_eq!(centroid(&Geom::MultiPoint(vec![[0.0, 0.0], [2.0, 4.0]])), Some([1.0, 2.0]));
        // A hole pulls the centre away from itself.
        let hole = vec![[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
        let c = centroid(&Geom::Polygon(vec![square(), hole])).unwrap();
        assert!(c[0] > 1.0 && c[1] > 1.0);
    }

    #[test]
    fn polygon_line_conversions_round_trip() {
        let p = Geom::Polygon(vec![square()]);
        let l = polygon_to_line(&p).unwrap();
        assert_eq!(l, Geom::Line(square()));
        assert_eq!(line_to_polygon(&l), Some(p));
        // An open line is closed.
        let open = Geom::Line(vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]);
        let Some(Geom::Polygon(r)) = line_to_polygon(&open) else { panic!() };
        assert_eq!(r[0].len(), 4);
        assert!(line_to_polygon(&Geom::Line(vec![[0.0, 0.0], [1.0, 0.0]])).is_none());
        assert!(polygon_to_line(&Geom::Point([0.0, 0.0])).is_none());
    }

    #[test]
    fn points_reverse_and_rounding() {
        let p = Geom::Polygon(vec![square()]);
        assert_eq!(geometry_to_points(&p), Some(Geom::MultiPoint(square()[..4].to_vec())));
        assert_eq!(geometry_to_points(&Geom::Point([1.0, 2.0])), Some(Geom::Point([1.0, 2.0])));
        let Geom::Line(r) = reverse(&Geom::Line(vec![[0.0, 0.0], [1.0, 2.0]])) else { panic!() };
        assert_eq!(r, vec![[1.0, 2.0], [0.0, 0.0]]);
        assert_eq!(reverse(&reverse(&p)), p);
        assert_eq!(round_to(&Geom::Point([1.23456, 2.34567]), 2), Geom::Point([1.23, 2.35]));
        assert_eq!(bbox_polygon([0.0, 0.0, 2.0, 2.0]), p);
    }

    #[test]
    fn boolean_operations_on_overlapping_squares() {
        let a = Geom::Polygon(vec![square()]);
        let b = a.map(&|p| [p[0] + 1.0, p[1] + 1.0]);
        let area = |g: &Option<Geom>| g.as_ref().map_or(0.0, |g| g.parts().iter().map(|p| if let Geom::Polygon(r) = p { crate::geo_calc::polygon_area_m2(r) } else { 0.0 }).sum::<f64>());
        let one = area(&Some(a.clone()));
        let u = boolean(Boolean::Union, &[a.clone(), b.clone()]).unwrap();
        let i = boolean(Boolean::Intersection, &[a.clone(), b.clone()]).unwrap();
        let d = boolean(Boolean::Difference, &[a.clone(), b.clone()]).unwrap();
        assert!((area(&u) / one - 1.75).abs() < 0.02, "{}", area(&u) / one);
        assert!((area(&i) / one - 0.25).abs() < 0.02);
        assert!((area(&d) / one - 0.75).abs() < 0.02);
        let far = a.map(&|p| [p[0] + 10.0, p[1]]);
        assert_eq!(boolean(Boolean::Intersection, &[a.clone(), far]).unwrap(), None);
        assert!(boolean(Boolean::Union, std::slice::from_ref(&a)).is_err());
        assert!(boolean(Boolean::Union, &[a, Geom::Point([0.0, 0.0])]).is_err());
    }

    #[test]
    fn buffers_are_in_metres() {
        let Some(Geom::Polygon(r)) = buffer(&Geom::Point([10.0, 60.0]), 1000.0) else { panic!() };
        let area = crate::geo_calc::ring_area_m2(&r[0]);
        assert!((area / (std::f64::consts::PI * 1e6) - 1.0).abs() < 0.02, "{area}");
        assert!(r[0].iter().all(|p| (crate::geo_calc::distance_m([10.0, 60.0], *p) - 1000.0).abs() < 15.0));
        let line = Geom::Line(vec![[10.0, 60.0], [10.1, 60.0]]);
        let Some(Geom::Polygon(b)) = buffer(&line, 500.0) else { panic!() };
        assert!(crate::geo_calc::ring_area_m2(&b[0]) > 1.0e6);
        // Shrinking a polygon makes it smaller; shrinking it away leaves nothing.
        let sq = Geom::Polygon(vec![vec![[10.0, 60.0], [10.01, 60.0], [10.01, 60.01], [10.0, 60.01], [10.0, 60.0]]]);
        let Some(Geom::Polygon(s)) = buffer(&sq, -100.0) else { panic!() };
        assert!(crate::geo_calc::ring_area_m2(&s[0]) < crate::geo_calc::polygon_area_m2(&[match &sq { Geom::Polygon(r) => r[0].clone(), _ => unreachable!() }]));
        assert_eq!(buffer(&sq, -5000.0), None);
    }

    #[test]
    fn measuring_a_polygon_counts_outline_and_area() {
        let (len, area) = measure(&Geom::Polygon(vec![square()]));
        assert!(len > 800_000.0 && len < 900_000.0, "{len}");
        assert!(area > 4.0e10 && area < 5.0e10, "{area}");
    }
}
