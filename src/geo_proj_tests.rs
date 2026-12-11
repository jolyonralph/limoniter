use super::*;

/// Places worked out by PROJ (cs2cs 8.2.1) for the same codes: (lon, lat, easting, northing).
const ARCTIC: [(f64, f64, f64, f64); 4] = [(10.0, 80.0, 189_134.028, -1_072_632.372), (0.0, 71.0, 0.0, -2_082_760.109), (-120.0, 75.0, -1_419_227.916, 819_391.619), (-45.0, 85.0, -384_378.507, -384_378.507)];
const ANTARCTIC: [(f64, f64, f64, f64); 3] = [(44.0, -73.0, 1_292_213.779, 1_338_126.540), (150.0, -60.0, 1_666_567.014, -2_886_578.742), (100.0, -85.0, 535_334.894, -94_393.986)];
const ALASKA: [(f64, f64, f64, f64); 4] = [(10.0, 80.0, 2_380_651.707, 3_045_831.971), (0.0, 71.0, 3_064_108.499, 3_843_089.985), (-120.0, 75.0, 2_837_275.097, 549_796.992), (-45.0, 85.0, 2_536_530.640, 2_143_762.952)];

#[test]
fn polar_maps_agree_with_proj() {
    for (map, table) in [(Projection::Arctic, &ARCTIC[..]), (Projection::Antarctic, &ANTARCTIC[..]), (Projection::ArcticEsri, &ALASKA[..])] {
        for &(lon, lat, e, n) in table {
            let [x, y] = map.metres(lon, lat);
            assert!((x - e).abs() < 0.01 && (y - n).abs() < 0.01, "{map:?} {lon} {lat}: {x} {y} not {e} {n}");
        }
    }
}

#[test]
fn every_map_round_trips_in_its_own_coordinates() {
    let places = [(0.0, 0.0), (13.4, 52.5), (-122.4, 37.8), (151.2, -33.9), (179.0, 84.0), (-179.0, -60.0), (45.0, 71.0), (-150.0, 89.5)];
    for map in ALL {
        let (south, north) = map.lat_range();
        for (lon, lat) in places {
            if lat < south || lat > north {
                continue;
            }
            let w = map.world(lon, lat);
            let [l, a] = map.lon_lat(w);
            assert!((a - lat).abs() < 1e-8, "{map:?} lat {lat}: {a}");
            assert!((l - lon).abs() < 1e-7, "{map:?} lon {lon}: {l}");
        }
    }
}

#[test]
fn the_world_square_is_laid_out_as_the_tiles_are() {
    // Esri's Arctic level 0 tile reaches from its origin; the pole is at 2,000,000 m from the false origin.
    let w = Projection::ArcticEsri.world(0.0, 90.0);
    assert!((w[0] - (28_567_784.109_255 + 2_000_000.0) / POLAR_SIDE).abs() < 1e-9);
    assert!((w[1] - (32_567_784.109_255 - 2_000_000.0) / POLAR_SIDE).abs() < 1e-9);
    // North is up for a polar map with the central meridian at the bottom: Greenwich is below the Arctic pole.
    let (pole, below) = (Projection::Arctic.world(0.0, 90.0), Projection::Arctic.world(0.0, 70.0));
    assert!(below[1] > pole[1] && (below[0] - pole[0]).abs() < 1e-12);
    // South map: the pole is where lon 0 is above... Greenwich is above the Antarctic pole.
    let (pole, above) = (Projection::Antarctic.world(0.0, -90.0), Projection::Antarctic.world(0.0, -70.0));
    assert!(above[1] < pole[1]);
}

#[test]
fn the_moon_is_mercator_with_its_own_radius() {
    let (earth, moon) = (Projection::Mercator, Projection::Moon);
    assert_eq!(earth.world(40.0, 30.0), moon.world(40.0, 30.0));
    let (e, m) = (earth.metres(90.0, 0.0), moon.metres(90.0, 0.0));
    assert!((e[0] - 6_378_137.0 * PI / 2.0).abs() < 1e-6);
    assert!((m[0] - 1_737_000.0 * PI / 2.0).abs() < 1e-6);
    // A pixel on the Moon is the Moon's share of a pixel on the Earth.
    let ratio = moon.metres_per_pixel(0.0, 3.0) / earth.metres_per_pixel(0.0, 3.0);
    assert!((ratio - 1_737_000.0 / 6_378_137.0).abs() < 1e-9);
    assert!(!moon.is_earth());
}

#[test]
fn scale_is_true_at_the_standard_parallel() {
    // At 71 degrees the 3995 map's pixels are as long as the zoom says; near the pole they are a little shorter.
    let at_71 = Projection::Arctic.metres_per_pixel(71.0, 4.0);
    let plain = POLAR_SIDE / (256.0 * 16.0);
    assert!((at_71 - plain).abs() / plain < 1e-6, "{at_71} {plain}");
    assert!(Projection::Arctic.metres_per_pixel(89.0, 4.0) > at_71);
}

#[test]
fn ids_are_remembered_and_read_back() {
    for map in ALL {
        assert_eq!(Projection::from_id(map.id()), Some(map));
    }
    assert_eq!(Projection::from_id("flat"), None);
}

#[test]
fn a_box_near_a_pole_has_bounds_that_hold_its_corners() {
    let b = Projection::Arctic.world_bounds([-60.0, 70.0, 60.0, 85.0]);
    for (lon, lat) in [(-60.0, 70.0), (60.0, 70.0), (0.0, 85.0)] {
        let w = Projection::Arctic.world(lon, lat);
        assert!(w[0] >= b[0] - 1e-9 && w[0] <= b[2] + 1e-9 && w[1] >= b[1] - 1e-9 && w[1] <= b[3] + 1e-9);
    }
}
