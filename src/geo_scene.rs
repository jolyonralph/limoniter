//! What the GeoJSON map draws and picks, worked out without a window: the data projected to the world square,
//! thinned for each zoom (Douglas-Peucker, kept per level), polygons cut into triangles on demand, and what's
//! under a point. See `geo_view` for the drawing.

use crate::geo_math::{self as gm, P, Triangles};
use crate::geo_proj::Projection;
use crate::geojson::{Geo, Shape};
use std::collections::HashMap;
use std::sync::Arc;

/// A polygon with more points than this (after thinning) is outlined but not filled: cutting it up would be too slow.
pub const MOST_FILL_POINTS: usize = 6000;
/// How many zoom levels' thinned copies are kept.
const KEEP_LEVELS: usize = 6;

pub enum Part {
    Point(P),
    Line(Vec<P>),
    Polygon(Vec<Vec<P>>),
}

pub struct Item {
    pub part: Part,
    /// x lowest, y lowest, x highest, y highest, in the world square.
    pub bounds: [f64; 4],
}

/// Every feature's parts in the world square, in the order of `Geo::features`.
pub struct Projected {
    pub features: Vec<Vec<Item>>,
    pub proj: Projection,
}

fn bounds_of<'a>(points: impl Iterator<Item = &'a P>) -> [f64; 4] {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for p in points {
        b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
    }
    b
}

impl Projected {
    #[cfg(test)]
    pub fn new(geo: &Geo) -> Self {
        Self::with(geo, Projection::Mercator)
    }

    /// The features laid on a map of this projection.
    pub fn with(geo: &Geo, proj: Projection) -> Self {
        let project = |p: &[f64; 2]| proj.world(p[0], p[1]);
        let features = geo
            .features
            .iter()
            .map(|f| {
                f.shapes
                    .iter()
                    .map(|s| match s {
                        Shape::Point(p) => {
                            let w = project(p);
                            Item { part: Part::Point(w), bounds: [w[0], w[1], w[0], w[1]] }
                        }
                        Shape::Line(l) => {
                            let pts: Vec<P> = l.iter().map(project).collect();
                            Item { bounds: bounds_of(pts.iter()), part: Part::Line(pts) }
                        }
                        Shape::Polygon(rings) => {
                            let rs: Vec<Vec<P>> = rings.iter().map(|r| r.iter().map(project).collect()).collect();
                            Item { bounds: bounds_of(rs.iter().flatten()), part: Part::Polygon(rs) }
                        }
                    })
                    .collect()
            })
            .collect();
        Projected { features, proj }
    }

    /// The same with every line and ring thinned to this tolerance (in world units).
    fn thinned(&self, tolerance: f64) -> Projected {
        let features = self
            .features
            .iter()
            .map(|items| {
                items
                    .iter()
                    .map(|item| {
                        let part = match &item.part {
                            Part::Point(p) => Part::Point(*p),
                            Part::Line(l) => Part::Line(gm::simplify(l, tolerance)),
                            Part::Polygon(rings) => Part::Polygon(rings.iter().map(|r| gm::simplify_ring(r, tolerance)).collect()),
                        };
                        Item { part, bounds: item.bounds }
                    })
                    .collect()
            })
            .collect();
        Projected { features, proj: self.proj }
    }

    pub fn point_count(&self) -> usize {
        self.features
            .iter()
            .flatten()
            .map(|i| match &i.part {
                Part::Point(_) => 1,
                Part::Line(l) => l.len(),
                Part::Polygon(r) => r.iter().map(Vec::len).sum(),
            })
            .sum()
    }
}

/// The projected data and its thinned copies.
pub struct Scene {
    pub full: Arc<Projected>,
    levels: HashMap<u32, Arc<Projected>>,
    fills: HashMap<(u32, usize, usize), Option<Arc<Triangles>>>,
}

/// The whole zoom level whose thinning serves a zoom.
pub fn level_of(zoom: f64) -> u32 {
    zoom.floor().clamp(0.0, 24.0) as u32
}

impl Scene {
    pub fn new(geo: &Geo) -> Self {
        Self::with(geo, Projection::Mercator)
    }

    pub fn with(geo: &Geo, proj: Projection) -> Self {
        Scene { full: Arc::new(Projected::with(geo, proj)), levels: HashMap::new(), fills: HashMap::new() }
    }

    /// The data thinned so no pixel's worth of detail is lost at this zoom: lines are kept to within 0.4 pixel.
    pub fn at_zoom(&mut self, zoom: f64) -> Arc<Projected> {
        let level = level_of(zoom);
        if let Some(have) = self.levels.get(&level) {
            return have.clone();
        }
        if self.levels.len() >= KEEP_LEVELS {
            self.levels.clear();
            self.fills.clear();
        }
        let tolerance = 0.4 / (gm::TILE * 2f64.powi(level as i32));
        // A small file isn't thinned.
        let made = if self.full.point_count() < 2000 { self.full.clone() } else { Arc::new(self.full.thinned(tolerance)) };
        self.levels.insert(level, made.clone());
        made
    }

    /// A polygon's triangles at this zoom, made the first time they're asked for. None if it's too big or not a polygon.
    pub fn fill(&mut self, zoom: f64, feature: usize, part: usize, rings: &[Vec<P>]) -> Option<Arc<Triangles>> {
        let key = (level_of(zoom), feature, part);
        if let Some(have) = self.fills.get(&key) {
            return have.clone();
        }
        let made = if rings.iter().map(Vec::len).sum::<usize>() > MOST_FILL_POINTS { None } else { gm::triangulate(rings).map(Arc::new) };
        self.fills.insert(key, made.clone());
        made
    }
}

/// What the pointer is on: `at` is a place in the world square and `per_pixel` the world units in a pixel. Points and
/// lines within `reach` pixels win over a polygon the pointer is inside; later features win over earlier.
pub fn pick(data: &Projected, at: P, per_pixel: f64, reach: f64) -> Option<usize> {
    let margin = reach * per_pixel;
    let near = |b: &[f64; 4], m: f64| at[0] >= b[0] - m && at[0] <= b[2] + m && at[1] >= b[1] - m && at[1] <= b[3] + m;
    for (index, items) in data.features.iter().enumerate().rev() {
        for item in items {
            if !near(&item.bounds, margin) {
                continue;
            }
            let hit = match &item.part {
                Part::Point(p) => gm::distance_to_segment(at, *p, *p) <= margin * 1.4,
                Part::Line(l) => gm::distance_to_line(at, l) <= margin,
                Part::Polygon(_) => false,
            };
            if hit {
                return Some(index);
            }
        }
    }
    for (index, items) in data.features.iter().enumerate().rev() {
        for item in items {
            if let Part::Polygon(rings) = &item.part
                && near(&item.bounds, 0.0)
                && gm::inside_polygon(at, rings)
            {
                return Some(index);
            }
            // The edge of a polygon counts too, when the polygon is too small to point at.
            if let Part::Polygon(rings) = &item.part
                && near(&item.bounds, margin)
                && rings.iter().any(|r| gm::distance_to_line(at, r) <= margin)
            {
                return Some(index);
            }
        }
    }
    None
}

/// A vertex of a feature: which, and where it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VertexHit {
    /// Index into `Geo::features` (and `Projected::features`).
    pub feature: usize,
    /// Index into that feature's `shapes` (and `shape_spans`).
    pub shape: usize,
    /// Which ring of a polygon (0 is the outer one); 0 for points and lines.
    pub ring: usize,
    /// Index of the position in the point, line or ring (a polygon's closing position is not offered).
    pub index: usize,
    /// Where it is, in the world square.
    pub at: P,
}

/// The vertex nearest `at` and within `reach` pixels, of the data as read (not thinned, so these are the file's own
/// positions: pass `scene.full`). `per_pixel` is the world units in a pixel.
pub fn pick_vertex(data: &Projected, at: P, per_pixel: f64, reach: f64) -> Option<VertexHit> {
    let margin = reach * per_pixel;
    let mut best: Option<(f64, VertexHit)> = None;
    let mut consider = |p: P, feature: usize, shape: usize, ring: usize, index: usize| {
        let d = ((p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2)).sqrt();
        if d <= margin && best.as_ref().is_none_or(|(b, _)| d <= *b) {
            best = Some((d, VertexHit { feature, shape, ring, index, at: p }));
        }
    };
    for (feature, items) in data.features.iter().enumerate() {
        for (shape, item) in items.iter().enumerate() {
            let b = &item.bounds;
            if at[0] < b[0] - margin || at[0] > b[2] + margin || at[1] < b[1] - margin || at[1] > b[3] + margin {
                continue;
            }
            match &item.part {
                Part::Point(p) => consider(*p, feature, shape, 0, 0),
                Part::Line(l) => l.iter().enumerate().for_each(|(i, p)| consider(*p, feature, shape, 0, i)),
                Part::Polygon(rings) => {
                    for (r, ring) in rings.iter().enumerate() {
                        ring.iter().take(ring.len().saturating_sub(1)).enumerate().for_each(|(i, p)| consider(*p, feature, shape, r, i));
                    }
                }
            }
        }
    }
    best.map(|(_, hit)| hit)
}

/// A centre and zoom that show a box of longitudes and latitudes in a view of this many pixels, with some margin.
#[cfg(test)]
pub fn fit(bbox: [f64; 4], width: f64, height: f64) -> (P, f64) {
    fit_in(Projection::Mercator, bbox, width, height)
}

/// As `fit`, on a map of this projection.
pub fn fit_in(proj: Projection, bbox: [f64; 4], width: f64, height: f64) -> (P, f64) {
    let wb = proj.world_bounds(bbox);
    let (a, b) = ([wb[0], wb[1]], [wb[2], wb[3]]);
    let centre = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let (w, h) = ((b[0] - a[0]).max(1e-9), (b[1] - a[1]).max(1e-9));
    let (usable_w, usable_h) = ((width - 40.0).max(50.0), (height - 40.0).max(50.0));
    let zoom = (usable_w / (w * gm::TILE)).min(usable_h / (h * gm::TILE)).log2();
    (centre, zoom.clamp(0.0, 16.0))
}

/// The centre after changing zoom with `mouse` (pixels from the view's centre) staying over the same place.
pub fn zoom_about(centre: P, zoom: f64, new_zoom: f64, mouse: P) -> P {
    let (old, new) = (gm::TILE * 2f64.powf(zoom), gm::TILE * 2f64.powf(new_zoom));
    [centre[0] + mouse[0] * (1.0 / old - 1.0 / new), centre[1] + mouse[1] * (1.0 / old - 1.0 / new)]
}

#[cfg(test)]
#[path = "geo_scene_tests.rs"]
mod tests;
