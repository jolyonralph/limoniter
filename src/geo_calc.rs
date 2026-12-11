//! Lengths, areas and circles on the Earth for the GeoJSON editor, with no window. Everything is a spherical
//! approximation (a sphere of the mean radius, 6,371,008.8 m): lengths are great-circle (haversine), areas come from
//! the spherical excess of the ring. Against the WGS84 ellipsoid that is within about 0.3 percent, which is the
//! sentence the editor shows beside the numbers.

use crate::geojson::Pos;

/// The mean radius of the Earth, in metres.
pub const EARTH_RADIUS: f64 = 6_371_008.8;

thread_local! {
    /// The sphere lengths and areas are worked out on: the Earth, unless the map being edited is the Moon's.
    static BODY: std::cell::Cell<f64> = const { std::cell::Cell::new(EARTH_RADIUS) };
}

/// Measures on a sphere of this radius from now on (in this thread, which is the window's).
pub fn set_radius(metres: f64) {
    BODY.with(|b| b.set(metres));
}

/// The radius of the sphere being measured on.
pub fn radius() -> f64 {
    BODY.with(std::cell::Cell::get)
}

/// The great-circle distance between two positions, in metres.
pub fn distance_m(a: Pos, b: Pos) -> f64 {
    let (p1, p2) = (a[1].to_radians(), b[1].to_radians());
    let (dp, dl) = ((b[1] - a[1]).to_radians(), (b[0] - a[0]).to_radians());
    let h = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * radius() * h.sqrt().min(1.0).asin()
}

/// The length of a line (or of a ring's outline), in metres.
pub fn length_m(points: &[Pos]) -> f64 {
    points.windows(2).map(|w| distance_m(w[0], w[1])).sum()
}

/// The area enclosed by one ring in square metres (always positive; the ring may be closed or not).
pub fn ring_area_m2(ring: &[Pos]) -> f64 {
    if ring.len() < 3 {
        return 0.0;
    }
    let mut total = 0.0;
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        let mut dl = (b[0] - a[0]).to_radians();
        while dl > std::f64::consts::PI {
            dl -= 2.0 * std::f64::consts::PI;
        }
        while dl < -std::f64::consts::PI {
            dl += 2.0 * std::f64::consts::PI;
        }
        total += dl * (2.0 + a[1].to_radians().sin() + b[1].to_radians().sin());
    }
    (total * radius() * radius() / 2.0).abs()
}

/// A polygon's area: the outer ring less the holes.
pub fn polygon_area_m2(rings: &[Vec<Pos>]) -> f64 {
    let mut it = rings.iter();
    let outer = it.next().map_or(0.0, |r| ring_area_m2(r));
    (outer - it.map(|r| ring_area_m2(r)).sum::<f64>()).max(0.0)
}

/// The position `metres` from `from` along a compass bearing (degrees clockwise from north).
pub fn destination(from: Pos, bearing_deg: f64, metres: f64) -> Pos {
    let (d, b) = (metres / radius(), bearing_deg.to_radians());
    let (p1, l1) = (from[1].to_radians(), from[0].to_radians());
    let p2 = (p1.sin() * d.cos() + p1.cos() * d.sin() * b.cos()).asin();
    let l2 = l1 + (b.sin() * d.sin() * p1.cos()).atan2(d.cos() - p1.sin() * p2.sin());
    let mut lon = l2.to_degrees();
    // Stay near the longitude we started from rather than wrapping.
    while lon - from[0] > 180.0 {
        lon -= 360.0;
    }
    while lon - from[0] < -180.0 {
        lon += 360.0;
    }
    [lon, p2.to_degrees()]
}

#[cfg(test)]
/// The bearing from one position to another, in degrees from north, 0 to 360.
pub fn bearing(a: Pos, b: Pos) -> f64 {
    let (p1, p2, dl) = (a[1].to_radians(), b[1].to_radians(), (b[0] - a[0]).to_radians());
    let y = dl.sin() * p2.cos();
    let x = p1.cos() * p2.sin() - p1.sin() * p2.cos() * dl.cos();
    (y.atan2(x).to_degrees() + 360.0) % 360.0
}

/// A circle as a closed ring of `sides` sides (at least 3), starting due north and going clockwise.
pub fn circle_ring(centre: Pos, radius_m: f64, sides: usize) -> Vec<Pos> {
    let sides = sides.max(3);
    let mut ring: Vec<Pos> = (0..sides).map(|i| destination(centre, 360.0 * i as f64 / sides as f64, radius_m)).collect();
    ring.push(ring[0]);
    ring
}

/// A rectangle with sides along the parallels and meridians, from two opposite corners; closed, counterclockwise
/// as GeoJSON wants an outer ring.
pub fn rectangle_ring(a: Pos, b: Pos) -> Vec<Pos> {
    let (w, e) = (a[0].min(b[0]), a[0].max(b[0]));
    let (s, n) = (a[1].min(b[1]), a[1].max(b[1]));
    vec![[w, s], [e, s], [e, n], [w, n], [w, s]]
}

/// A length as people read it: metres under a kilometre, else kilometres.
pub fn length_text(m: f64) -> String {
    if m < 1000.0 { format!("{m:.1} m") } else if m < 100_000.0 { format!("{:.3} km", m / 1000.0) } else { format!("{:.1} km", m / 1000.0) }
}

/// An area as people read it.
pub fn area_text(m2: f64) -> String {
    if m2 < 10_000.0 {
        format!("{m2:.1} m\u{B2}")
    } else if m2 < 1_000_000.0 {
        format!("{:.3} ha", m2 / 10_000.0)
    } else {
        format!("{:.3} km\u{B2}", m2 / 1_000_000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_degree_of_latitude_is_about_111_km() {
        let d = distance_m([0.0, 0.0], [0.0, 1.0]);
        assert!((d - 111_195.0).abs() < 50.0, "{d}");
        assert!(distance_m([10.0, 50.0], [10.0, 50.0]) < 1e-6);
    }

    #[test]
    fn a_square_degree_at_the_equator() {
        let ring = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.0, 0.0]];
        let a = ring_area_m2(&ring);
        assert!((a - 12_364_000_000.0).abs() < 60_000_000.0, "{a}");
        // Winding doesn't matter, and a hole takes its area off.
        let mut rev = ring.clone();
        rev.reverse();
        assert!((ring_area_m2(&rev) - a).abs() < 1.0);
        let hole = vec![[0.25, 0.25], [0.75, 0.25], [0.75, 0.75], [0.25, 0.75], [0.25, 0.25]];
        let with = polygon_area_m2(&[ring, hole]);
        assert!((with - a * 0.75).abs() < a * 0.002);
    }

    #[test]
    fn destination_and_bearing_agree_and_circles_close() {
        let p = destination([10.0, 50.0], 90.0, 5000.0);
        assert!((distance_m([10.0, 50.0], p) - 5000.0).abs() < 0.5);
        assert!((bearing([10.0, 50.0], p) - 90.0).abs() < 0.2);
        let c = circle_ring([10.0, 50.0], 1000.0, 32);
        assert_eq!(c.len(), 33);
        assert_eq!(c[0], c[32]);
        assert!(c.iter().all(|q| (distance_m([10.0, 50.0], *q) - 1000.0).abs() < 0.5));
        let area = ring_area_m2(&c);
        assert!((area - std::f64::consts::PI * 1e6).abs() < 0.01 * std::f64::consts::PI * 1e6);
    }

    #[test]
    fn texts_are_readable() {
        assert_eq!(length_text(12.34), "12.3 m");
        assert_eq!(length_text(2500.0), "2.500 km");
        assert_eq!(area_text(2_000_000.0), "2.000 km\u{B2}");
    }
}
