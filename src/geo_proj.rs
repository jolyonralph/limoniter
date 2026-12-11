//! The map's projection: how longitude and latitude lie in the world square (0 to 1 each way, y down) that the whole
//! of the GeoJSON map is drawn in. Web Mercator is the usual one; the Moon is Web Mercator with the Moon's radius
//! (OpenPlanetary's tiles); the polar maps are polar stereographic on the WGS 84 ellipsoid, EPSG:3995 (Arctic),
//! EPSG:3031 (Antarctic) and EPSG:5936 (the Arctic as Esri's tiles lay it). No window here.
//!
//! Every projection's world square is the one tile of zoom 0 of its tile pyramid, so tiles of any of them are
//! placed the same way: tile (z, x, y) covers x/2^z .. (x+1)/2^z across the square.

use crate::geo_math::{MAX_LAT, P};
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Projection {
    /// Web Mercator (EPSG:3857) on the Earth.
    #[default]
    Mercator,
    /// Web Mercator on a sphere of the Moon's radius, 1,737,000 m.
    Moon,
    /// WGS 84 / NSIDC Sea Ice Polar Stereographic North (EPSG:3995), true to scale at 71 degrees north.
    Arctic,
    /// WGS 84 / EPSG Alaska Polar Stereographic (EPSG:5936), the Arctic map of Esri's tiles.
    ArcticEsri,
    /// WGS 84 / Antarctic Polar Stereographic (EPSG:3031), true to scale at 71 degrees south.
    Antarctic,
}

pub const ALL: [Projection; 5] = [Projection::Mercator, Projection::Moon, Projection::Arctic, Projection::ArcticEsri, Projection::Antarctic];

const EARTH_RADIUS: f64 = 6_378_137.0;
const MOON_RADIUS: f64 = 1_737_000.0;
/// The WGS 84 ellipsoid's first eccentricity.
const ECC: f64 = 0.081_819_190_842_621_49;
/// A polar world square's side in metres: 256 pixels of Esri's level 0 (238,810.813354 m a pixel).
const POLAR_SIDE: f64 = 256.0 * 238_810.813_354;

/// A polar stereographic map's constants.
struct Polar {
    north: bool,
    /// The central meridian, degrees.
    lon0: f64,
    /// Latitude of true scale in degrees (the pole's side), or None to use the scale factor at the pole.
    true_scale: Option<f64>,
    k0: f64,
    /// False easting and northing, metres.
    false_en: [f64; 2],
    /// The projected place of the world square's top left corner.
    origin: [f64; 2],
}

impl Projection {
    /// Short and lower case: what's remembered.
    pub fn id(self) -> &'static str {
        match self {
            Projection::Mercator => "mercator",
            Projection::Moon => "moon",
            Projection::Arctic => "arctic",
            Projection::ArcticEsri => "arctic-esri",
            Projection::Antarctic => "antarctic",
        }
    }

    pub fn from_id(id: &str) -> Option<Projection> {
        ALL.into_iter().find(|p| p.id() == id)
    }

    /// What the menu calls it (to be passed through `tr`).
    pub fn name(self) -> &'static str {
        match self {
            Projection::Mercator => "Earth (Web Mercator)",
            Projection::Moon => "The Moon (Web Mercator)",
            Projection::Arctic => "Arctic (EPSG:3995)",
            Projection::ArcticEsri => "Arctic for Esri's tiles (EPSG:5936)",
            Projection::Antarctic => "Antarctic (EPSG:3031)",
        }
    }

    /// The coordinate system's code, for the readout.
    pub fn code(self) -> &'static str {
        match self {
            Projection::Mercator => "EPSG:3857",
            Projection::Moon => "Moon Web Mercator",
            Projection::Arctic => "EPSG:3995",
            Projection::ArcticEsri => "EPSG:5936",
            Projection::Antarctic => "EPSG:3031",
        }
    }

    pub fn is_polar(self) -> bool {
        matches!(self, Projection::Arctic | Projection::ArcticEsri | Projection::Antarctic)
    }

    /// Whether the Earth's coastlines belong on this map (the Moon has none).
    pub fn is_earth(self) -> bool {
        self != Projection::Moon
    }

    /// The radius of the sphere a Mercator map is on.
    fn radius(self) -> f64 {
        if self == Projection::Moon { MOON_RADIUS } else { EARTH_RADIUS }
    }

    fn polar(self) -> Option<Polar> {
        let s = POLAR_SIDE;
        match self {
            Projection::Arctic => Some(Polar { north: true, lon0: 0.0, true_scale: Some(71.0), k0: 1.0, false_en: [0.0, 0.0], origin: [-s / 2.0, s / 2.0] }),
            Projection::ArcticEsri => Some(Polar { north: true, lon0: -150.0, true_scale: None, k0: 0.994, false_en: [2_000_000.0, 2_000_000.0], origin: [-28_567_784.109_255, 32_567_784.109_255] }),
            Projection::Antarctic => Some(Polar { north: false, lon0: 0.0, true_scale: Some(-71.0), k0: 1.0, false_en: [0.0, 0.0], origin: [-33_699_550.992_03, 33_699_551.017_03] }),
            _ => None,
        }
    }

    /// The radius of the sphere lengths and areas are measured on: the Moon's on its map, the Earth's mean otherwise.
    pub fn body_radius(self) -> f64 {
        if self == Projection::Moon { MOON_RADIUS } else { crate::geo_calc::EARTH_RADIUS }
    }

    /// The side of the world square in metres.
    pub fn side_metres(self) -> f64 {
        if self.is_polar() { POLAR_SIDE } else { 2.0 * PI * self.radius() }
    }

    /// The latitudes this map shows: (south, north). A polar map reaches well past the equator but not round the
    /// whole world.
    pub fn lat_range(self) -> (f64, f64) {
        match self {
            Projection::Mercator | Projection::Moon => (-MAX_LAT, MAX_LAT),
            Projection::Arctic | Projection::ArcticEsri => (-40.0, 90.0),
            Projection::Antarctic => (-90.0, 40.0),
        }
    }

    /// A longitude and latitude (degrees) as a place in the world square.
    pub fn world(self, lon: f64, lat: f64) -> P {
        match self.polar() {
            None => {
                let lat = lat.clamp(-MAX_LAT, MAX_LAT).to_radians();
                [(lon + 180.0) / 360.0, 0.5 - ((FRAC_PI_4 + lat / 2.0).tan().ln()) / (2.0 * PI)]
            }
            Some(p) => {
                let [x, y] = p.forward(lon, lat);
                [(x - p.origin[0]) / POLAR_SIDE, (p.origin[1] - y) / POLAR_SIDE]
            }
        }
    }

    /// The other way: a place in the world square as (longitude, latitude).
    pub fn lon_lat(self, w: P) -> P {
        match self.polar() {
            None => {
                let lon = w[0] * 360.0 - 180.0;
                let lat = (PI * (1.0 - 2.0 * w[1])).sinh().atan().to_degrees();
                [lon, lat]
            }
            Some(p) => p.inverse(p.origin[0] + w[0] * POLAR_SIDE, p.origin[1] - w[1] * POLAR_SIDE),
        }
    }

    /// The map's own coordinates in metres: easting and northing.
    pub fn metres(self, lon: f64, lat: f64) -> P {
        match self.polar() {
            None => {
                let r = self.radius();
                let lat = lat.clamp(-MAX_LAT, MAX_LAT).to_radians();
                [r * lon.to_radians(), r * (FRAC_PI_4 + lat / 2.0).tan().ln()]
            }
            Some(p) => p.forward(lon, lat),
        }
    }

    /// The way back from `metres`: a place in the map's own coordinates as (longitude, latitude).
    pub fn lon_lat_of_metres(self, [x, y]: P) -> P {
        match self.polar() {
            None => {
                let r = self.radius();
                [(x / r).to_degrees(), (2.0 * (y / r).exp().atan() - FRAC_PI_2).to_degrees()]
            }
            Some(p) => p.inverse(x, y),
        }
    }

    /// Metres across one pixel at this latitude and zoom.
    pub fn metres_per_pixel(self, lat: f64, zoom: f64) -> f64 {
        let pixel = self.side_metres() / (256.0 * 2f64.powf(zoom));
        match self.polar() {
            None => pixel * lat.to_radians().cos().abs().max(0.01),
            Some(p) => pixel / p.scale_at(lat),
        }
    }

    /// The box in the world square that holds a box of longitudes and latitudes (west, south, east, north): x lowest,
    /// y lowest, x highest, y highest. A polar map's box isn't square to the world, so the edges are walked.
    pub fn world_bounds(self, bbox: [f64; 4]) -> [f64; 4] {
        if !self.is_polar() {
            let (a, b) = (self.world(bbox[0], bbox[3]), self.world(bbox[2], bbox[1]));
            return [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])];
        }
        let mut out = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        let steps = 24;
        for i in 0..=steps {
            for j in 0..=steps {
                let lon = bbox[0] + (bbox[2] - bbox[0]) * f64::from(i) / f64::from(steps);
                let lat = bbox[1] + (bbox[3] - bbox[1]) * f64::from(j) / f64::from(steps);
                let w = self.world(lon, lat);
                out = [out[0].min(w[0]), out[1].min(w[1]), out[2].max(w[0]), out[3].max(w[1])];
            }
        }
        out
    }

    /// Where the map opens when there's nothing to fit: the whole world, or a polar map's pole.
    pub fn home(self) -> (P, f64) {
        match self {
            Projection::Mercator | Projection::Moon => ([0.5, 0.5], 1.0),
            Projection::Arctic | Projection::ArcticEsri => (self.world(0.0, 90.0), 3.0),
            Projection::Antarctic => (self.world(0.0, -90.0), 3.0),
        }
    }
}

impl Polar {
    /// m and t of the ellipsoid at a latitude (radians, north-pole side).
    fn m_t(lat: f64) -> (f64, f64) {
        let s = lat.sin();
        let m = lat.cos() / (1.0 - ECC * ECC * s * s).sqrt();
        let t = (FRAC_PI_4 - lat / 2.0).tan() / ((1.0 - ECC * s) / (1.0 + ECC * s)).powf(ECC / 2.0);
        (m, t)
    }

    /// The distance from the pole in metres, from t.
    fn rho(&self, t: f64) -> f64 {
        match self.true_scale {
            Some(ts) => {
                let (mc, tc) = Self::m_t(ts.abs().to_radians());
                EARTH_RADIUS * mc * t / tc
            }
            None => 2.0 * EARTH_RADIUS * self.k0 * t / ((1.0 + ECC).powf(1.0 + ECC) * (1.0 - ECC).powf(1.0 - ECC)).sqrt(),
        }
    }

    fn forward(&self, lon: f64, lat: f64) -> P {
        // Everything is worked out as for the north pole; the south is the mirror.
        let phi = if self.north { lat } else { -lat }.clamp(-89.9, 90.0).to_radians();
        let (_, t) = Self::m_t(phi);
        let rho = if phi >= FRAC_PI_2 { 0.0 } else { self.rho(t) };
        let dl = (lon - self.lon0).to_radians();
        let x = rho * dl.sin();
        let y = if self.north { -rho * dl.cos() } else { rho * dl.cos() };
        [x + self.false_en[0], y + self.false_en[1]]
    }

    fn inverse(&self, x: f64, y: f64) -> P {
        let (x, y) = (x - self.false_en[0], y - self.false_en[1]);
        let rho = x.hypot(y);
        let t = match self.true_scale {
            Some(ts) => {
                let (mc, tc) = Self::m_t(ts.abs().to_radians());
                rho * tc / (EARTH_RADIUS * mc)
            }
            None => rho * ((1.0 + ECC).powf(1.0 + ECC) * (1.0 - ECC).powf(1.0 - ECC)).sqrt() / (2.0 * EARTH_RADIUS * self.k0),
        };
        let chi = FRAC_PI_2 - 2.0 * t.atan();
        let (e2, e4, e6, e8) = (ECC.powi(2), ECC.powi(4), ECC.powi(6), ECC.powi(8));
        let phi = chi
            + (e2 / 2.0 + 5.0 * e4 / 24.0 + e6 / 12.0 + 13.0 * e8 / 360.0) * (2.0 * chi).sin()
            + (7.0 * e4 / 48.0 + 29.0 * e6 / 240.0 + 811.0 * e8 / 11520.0) * (4.0 * chi).sin()
            + (7.0 * e6 / 120.0 + 81.0 * e8 / 1120.0) * (6.0 * chi).sin()
            + (4279.0 * e8 / 161_280.0) * (8.0 * chi).sin();
        let dl = if rho == 0.0 { 0.0 } else if self.north { x.atan2(-y) } else { x.atan2(y) };
        let mut lon = self.lon0 + dl.to_degrees();
        while lon > 180.0 {
            lon -= 360.0;
        }
        while lon < -180.0 {
            lon += 360.0;
        }
        let lat = phi.to_degrees();
        [lon, if self.north { lat } else { -lat }]
    }

    /// How much the map magnifies at a latitude: 1 where it is true to scale.
    fn scale_at(&self, lat: f64) -> f64 {
        let phi = if self.north { lat } else { -lat }.clamp(-89.9, 89.99).to_radians();
        let (m, t) = Self::m_t(phi);
        (self.rho(t) / (EARTH_RADIUS * m)).max(1e-6)
    }
}

#[cfg(test)]
#[path = "geo_proj_tests.rs"]
mod tests;
