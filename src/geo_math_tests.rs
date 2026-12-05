use super::*;

fn square(x: f64, y: f64, s: f64) -> Vec<P> {
    vec![[x, y], [x + s, y], [x + s, y + s], [x, y + s], [x, y]]
}

fn filled(t: &Triangles) -> f64 {
    t.indices.chunks(3).map(|c| cross(t.points[c[0] as usize], t.points[c[1] as usize], t.points[c[2] as usize]).abs() / 2.0).sum()
}

#[test]
fn mercator_round_trips() {
    for (lon, lat) in [(0.0, 0.0), (-122.4, 37.8), (151.2, -33.9), (179.9, 84.0)] {
        let [l, a] = lon_lat(world(lon, lat));
        assert!((l - lon).abs() < 1e-9 && (a - lat).abs() < 1e-9, "{lon} {lat}");
    }
    assert_eq!(world(0.0, 0.0), [0.5, 0.5]);
    assert!(world(-180.0, 90.0)[1].abs() < 1e-9);
}

#[test]
fn scale_bar_lengths_are_round_and_fit() {
    assert_eq!(scale_length(130.0).0, 100.0);
    assert_eq!(scale_length(250.0).0, 200.0);
    assert_eq!(scale_length(7000.0).1, "5 km");
    assert_eq!(scale_length(1000.0).1, "1 km");
    assert_eq!(scale_length(0.0).0, 0.0);
    assert!(metres_per_pixel(60.0, 5.0) < metres_per_pixel(0.0, 5.0));
}

#[test]
fn simplify_keeps_ends_and_corners() {
    let line: Vec<P> = (0..100).map(|i| [f64::from(i), 0.0]).collect();
    assert_eq!(simplify(&line, 0.1), vec![[0.0, 0.0], [99.0, 0.0]]);
    let mut bent = line.clone();
    bent.extend((1..50).map(|i| [99.0, f64::from(i)]));
    let thin = simplify(&bent, 0.1);
    assert_eq!(thin, vec![[0.0, 0.0], [99.0, 0.0], [99.0, 49.0]]);
    // Wobble under the tolerance goes; over it stays.
    let wobble = vec![[0.0, 0.0], [1.0, 0.05], [2.0, 0.0], [3.0, 0.04], [4.0, 0.0]];
    assert_eq!(simplify(&wobble, 0.1).len(), 2);
    let spike = vec![[0.0, 0.0], [1.0, 0.0], [2.0, 2.0], [3.0, 0.0], [4.0, 0.0]];
    assert!(simplify(&spike, 0.1).contains(&[2.0, 2.0]));
}

#[test]
fn simplify_ring_stays_closed() {
    let mut ring = Vec::new();
    for i in 0..360 {
        let a = f64::from(i).to_radians();
        ring.push([a.cos() * 100.0, a.sin() * 100.0]);
    }
    ring.push(ring[0]);
    let thin = simplify_ring(&ring, 1.0);
    assert!(thin.len() < 60 && thin.len() >= 4);
    assert_eq!(thin.first(), thin.last());
}

#[test]
fn square_fills_completely() {
    let t = triangulate(&[square(0.0, 0.0, 10.0)]).unwrap();
    assert!((filled(&t) - 100.0).abs() < 1e-9);
    assert_eq!(t.indices.len(), 6);
}

#[test]
fn polygon_with_a_hole_leaves_it_empty() {
    let t = triangulate(&[square(0.0, 0.0, 10.0), square(3.0, 3.0, 4.0)]).unwrap();
    assert!((filled(&t) - 84.0).abs() < 1e-9, "{}", filled(&t));
    // No triangle's centre is in the hole.
    for c in t.indices.chunks(3) {
        let (a, b, d) = (t.points[c[0] as usize], t.points[c[1] as usize], t.points[c[2] as usize]);
        let centre = [(a[0] + b[0] + d[0]) / 3.0, (a[1] + b[1] + d[1]) / 3.0];
        assert!(!(centre[0] > 3.0 && centre[0] < 7.0 && centre[1] > 3.0 && centre[1] < 7.0));
    }
}

#[test]
fn two_holes_and_either_winding() {
    let mut outer = square(0.0, 0.0, 20.0);
    outer.reverse();
    let mut hole = square(12.0, 5.0, 4.0);
    hole.reverse();
    let t = triangulate(&[outer, square(2.0, 2.0, 5.0), hole]).unwrap();
    assert!((filled(&t) - (400.0 - 25.0 - 16.0)).abs() < 1e-9, "{}", filled(&t));
}

#[test]
fn concave_shape_fills() {
    // An L: 3 squares of 10.
    let l = vec![[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [10.0, 10.0], [10.0, 20.0], [0.0, 20.0], [0.0, 0.0]];
    let t = triangulate(&[l]).unwrap();
    assert!((filled(&t) - 300.0).abs() < 1e-9);
}

#[test]
fn nothing_to_fill() {
    assert!(triangulate(&[]).is_none());
    assert!(triangulate(&[vec![[0.0, 0.0], [1.0, 1.0], [0.0, 0.0]]]).is_none());
}

#[test]
fn hit_tests() {
    let rings = vec![square(0.0, 0.0, 10.0), square(3.0, 3.0, 4.0)];
    assert!(inside_polygon([1.0, 1.0], &rings));
    assert!(!inside_polygon([5.0, 5.0], &rings));
    assert!(!inside_polygon([11.0, 5.0], &rings));
    assert!((distance_to_segment([5.0, 3.0], [0.0, 0.0], [10.0, 0.0]) - 3.0).abs() < 1e-12);
    assert!((distance_to_segment([13.0, 4.0], [0.0, 0.0], [10.0, 0.0]) - 5.0).abs() < 1e-12);
    assert!((distance_to_line([5.0, 1.0], &[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]) - 1.0).abs() < 1e-12);
}
