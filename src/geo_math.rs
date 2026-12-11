//! The arithmetic of the GeoJSON map, with no window: Web Mercator, thinning lines, filling polygons with holes
//! (ear clipping), and finding what's under the pointer.

/// A point in the plane.
pub type P = [f64; 2];

/// The most latitude Web Mercator can show.
pub const MAX_LAT: f64 = 85.051_128_779_806_59;

/// The side of the whole world in pixels at zoom 0.
pub const TILE: f64 = 256.0;

/// A longitude and latitude as a place in the world square: x from 0 (180 degrees west) to 1, y from 0 (north) to 1.
pub fn world(lon: f64, lat: f64) -> P {
    let lat = lat.clamp(-MAX_LAT, MAX_LAT).to_radians();
    [(lon + 180.0) / 360.0, 0.5 - ((std::f64::consts::FRAC_PI_4 + lat / 2.0).tan().ln()) / (2.0 * std::f64::consts::PI)]
}

/// The other way: a place in the world square as (longitude, latitude).
pub fn lon_lat(p: P) -> P {
    let lon = p[0] * 360.0 - 180.0;
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * p[1])).sinh().atan().to_degrees();
    [lon, lat]
}

/// Metres across one pixel at this latitude and zoom.
#[cfg(test)]
pub fn metres_per_pixel(lat: f64, zoom: f64) -> f64 {
    156_543.033_92 * lat.to_radians().cos().abs().max(0.01) / 2f64.powf(zoom)
}

/// A round length (1, 2 or 5 times a power of ten metres) that is no longer than `most` metres, and how to write it.
pub fn scale_length(most: f64) -> (f64, String) {
    if !(most > 0.0 && most.is_finite()) {
        return (0.0, String::new());
    }
    let power = 10f64.powf(most.log10().floor());
    let metres = [5.0, 2.0, 1.0].iter().map(|m| m * power).find(|m| *m <= most).unwrap_or(power);
    let label = if metres >= 1000.0 { format!("{} km", metres / 1000.0) } else { format!("{metres} m") };
    (metres, label)
}

/// Thins a line so no point left is further than `tolerance` from the line drawn through those that are
/// (Douglas-Peucker). The first and last points always stay.
pub fn simplify(points: &[P], tolerance: f64) -> Vec<P> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut stack = vec![(0usize, points.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let mut far = (0.0, 0);
        for i in a + 1..b {
            let d = distance_to_segment(points[i], points[a], points[b]);
            if d > far.0 {
                far = (d, i);
            }
        }
        if far.0 > tolerance {
            keep[far.1] = true;
            stack.push((a, far.1));
            stack.push((far.1, b));
        }
    }
    points.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

/// Thins a closed ring (first point repeated at the end), keeping at least a triangle if it has one.
pub fn simplify_ring(ring: &[P], tolerance: f64) -> Vec<P> {
    if ring.len() <= 4 {
        return ring.to_vec();
    }
    let open = &ring[..ring.len() - 1];
    // Split at the point furthest from the first, so the start isn't treated as a stray end.
    let far = (1..open.len()).max_by(|a, b| dist2(open[*a], open[0]).total_cmp(&dist2(open[*b], open[0]))).unwrap_or(1);
    let mut first = simplify(&open[..=far], tolerance);
    let mut rest: Vec<P> = open[far..].to_vec();
    rest.push(open[0]);
    let rest = simplify(&rest, tolerance);
    first.pop();
    first.extend(rest);
    if first.len() < 4 {
        return ring.to_vec();
    }
    first
}

fn dist2(a: P, b: P) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

/// How far a point is from a segment.
pub fn distance_to_segment(p: P, a: P, b: P) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    if len2 == 0.0 {
        return dist2(p, a).sqrt();
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0);
    dist2(p, [a[0] + t * dx, a[1] + t * dy]).sqrt()
}

/// How far a point is from a line.
pub fn distance_to_line(p: P, line: &[P]) -> f64 {
    line.windows(2).map(|w| distance_to_segment(p, w[0], w[1])).fold(f64::INFINITY, f64::min)
}

/// Whether a point is inside a polygon given as rings: inside the outer ring and not inside a hole.
pub fn inside_polygon(p: P, rings: &[Vec<P>]) -> bool {
    let mut inside = false;
    for ring in rings {
        for w in ring.windows(2) {
            let (a, b) = (w[0], w[1]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
                inside = !inside;
            }
        }
    }
    inside
}

fn cross(o: P, a: P, b: P) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

fn area(points: &[P], ring: &[usize]) -> f64 {
    let mut sum = 0.0;
    for i in 0..ring.len() {
        let (a, b) = (points[ring[i]], points[ring[(i + 1) % ring.len()]]);
        sum += a[0] * b[1] - b[0] * a[1];
    }
    sum / 2.0
}

/// Whether p is in the triangle (either way round), edges included.
fn in_triangle(p: P, a: P, b: P, c: P) -> bool {
    let (d1, d2, d3) = (cross(a, b, p), cross(b, c, p), cross(c, a, p));
    let negative = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let positive = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(negative && positive)
}

/// A polygon cut into triangles: the points, and three indices into them for each triangle.
pub struct Triangles {
    pub points: Vec<P>,
    pub indices: Vec<u32>,
}

/// Cuts a polygon with holes into triangles. `rings` are closed (the last point is the first again), the outer ring
/// first. None if there's nothing to fill.
pub fn triangulate(rings: &[Vec<P>]) -> Option<Triangles> {
    let mut points: Vec<P> = Vec::new();
    let mut lists: Vec<Vec<usize>> = Vec::new();
    for ring in rings {
        let body = if ring.len() > 1 && ring.first() == ring.last() { &ring[..ring.len() - 1] } else { &ring[..] };
        let start = points.len();
        let mut list: Vec<usize> = Vec::new();
        for (i, p) in body.iter().enumerate() {
            if i > 0 && *p == body[i - 1] {
                continue;
            }
            points.push(*p);
            list.push(start + list.len());
        }
        if list.len() < 3 {
            // Not a ring at all; drop its points (they're unused, which does no harm).
            if lists.is_empty() {
                return None;
            }
            continue;
        }
        lists.push(list);
    }
    let mut outer = lists.first()?.clone();
    if area(&points, &outer) < 0.0 {
        outer.reverse();
    }
    let mut holes: Vec<Vec<usize>> = lists[1..].to_vec();
    for h in &mut holes {
        if area(&points, h) > 0.0 {
            h.reverse();
        }
    }
    // The hole reaching furthest to the right goes first.
    let right = |h: &Vec<usize>| h.iter().map(|i| points[*i][0]).fold(f64::NEG_INFINITY, f64::max);
    holes.sort_by(|a, b| right(b).total_cmp(&right(a)));
    for hole in holes {
        bridge(&points, &mut outer, &hole);
    }
    let indices = ear_clip(&points, outer);
    if indices.is_empty() { None } else { Some(Triangles { points, indices }) }
}

/// Joins a hole into the polygon by a cut from its rightmost point to a point of the polygon that it can see.
fn bridge(points: &[P], poly: &mut Vec<usize>, hole: &[usize]) {
    let m_at = (0..hole.len()).max_by(|a, b| points[hole[*a]][0].total_cmp(&points[hole[*b]][0])).unwrap_or(0);
    let m = points[hole[m_at]];
    // The nearest edge of the polygon to the right of it.
    let mut best: Option<(f64, usize)> = None;
    for i in 0..poly.len() {
        let (a, b) = (points[poly[i]], points[poly[(i + 1) % poly.len()]]);
        if (a[1] <= m[1] && b[1] >= m[1] || b[1] <= m[1] && a[1] >= m[1]) && a[1] != b[1] {
            let x = a[0] + (m[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
            if x >= m[0] && best.is_none_or(|(bx, _)| x < bx) {
                best = Some((x, i));
            }
        }
    }
    let Some((x, edge)) = best else { return };
    let (ia, ib) = (edge, (edge + 1) % poly.len());
    let mut at = if points[poly[ia]][0] > points[poly[ib]][0] { ia } else { ib };
    let hit = [x, m[1]];
    // Any point of the polygon inside the triangle (m, hit, that end) is in the way; the nearest in angle is taken.
    let p0 = points[poly[at]];
    let mut best_angle = f64::INFINITY;
    for (i, &v) in poly.iter().enumerate() {
        let q = points[v];
        if i != at && q[0] >= m[0] && in_triangle(q, m, hit, p0) && q != hit && q != m {
            let angle = ((q[1] - m[1]).abs()) / (q[0] - m[0]).max(1e-300);
            if angle < best_angle {
                best_angle = angle;
                at = i;
            }
        }
    }
    let mut joined: Vec<usize> = poly[..=at].to_vec();
    for k in 0..=hole.len() {
        joined.push(hole[(m_at + k) % hole.len()]);
    }
    joined.push(poly[at]);
    joined.extend_from_slice(&poly[at + 1..]);
    *poly = joined;
}

fn ear_clip(points: &[P], mut v: Vec<usize>) -> Vec<u32> {
    let mut out = Vec::with_capacity(v.len() * 3);
    let mut misses = 0;
    let mut i = 0;
    while v.len() > 3 {
        let n = v.len();
        let (a, b, c) = (v[(i + n - 1) % n], v[i % n], v[(i + 1) % n]);
        let (pa, pb, pc) = (points[a], points[b], points[c]);
        let turn = cross(pa, pb, pc);
        let mut ear = turn > 0.0;
        if ear {
            for &w in &v {
                if w == a || w == b || w == c {
                    continue;
                }
                let q = points[w];
                if q != pa && q != pb && q != pc && in_triangle(q, pa, pb, pc) {
                    ear = false;
                    break;
                }
            }
        }
        if ear || turn == 0.0 || misses > n {
            if ear {
                out.extend([a as u32, b as u32, c as u32]);
            }
            v.remove(i % n);
            misses = 0;
        } else {
            misses += 1;
            i += 1;
        }
        if !v.is_empty() {
            i %= v.len();
        }
    }
    if v.len() == 3 && cross(points[v[0]], points[v[1]], points[v[2]]) > 0.0 {
        out.extend(v.iter().map(|i| *i as u32));
    }
    out
}

#[cfg(test)]
#[path = "geo_math_tests.rs"]
mod tests;
