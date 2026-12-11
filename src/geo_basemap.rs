//! The offline base map of the GeoJSON preview: Natural Earth's coastlines, land borders and lakes, packed in
//! `data/basemap/basemap.bin` by `tools/gen_basemap.py` (public domain; see `data/basemap/README-sources.txt`).
//! No window here.

use crate::geo_math::{P, world};
use crate::geo_proj::Projection;
use std::sync::OnceLock;

const PACKED: &[u8] = include_bytes!("../data/basemap/basemap.bin");

/// Which lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    Coast,
    Border,
    Lake,
}

/// One scale's paths, in the world square (see `geo_math::world`), with each path's bounds.
#[derive(Default)]
pub struct Scale {
    pub coast: Vec<Path>,
    pub border: Vec<Path>,
    pub lake: Vec<Path>,
}

pub struct Path {
    pub points: Vec<P>,
    /// The same places as (longitude, latitude), for laying the map out in another projection.
    pub lon_lat: Vec<P>,
    /// x lowest, y lowest, x highest, y highest.
    pub bounds: [f64; 4],
}

impl Scale {
    pub fn layer(&self, layer: Layer) -> &[Path] {
        match layer {
            Layer::Coast => &self.coast,
            Layer::Border => &self.border,
            Layer::Lake => &self.lake,
        }
    }
}

/// The map at 1:110m and at 1:50m. Empty if the packed data can't be read.
pub struct Basemap {
    pub coarse: Scale,
    pub fine: Scale,
}

impl Basemap {
    /// Which scale suits a zoom (256-pixel tiles).
    pub fn for_zoom(&self, zoom: f64) -> &Scale {
        if zoom < 3.5 { &self.coarse } else { &self.fine }
    }
}

struct Bytes<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bytes<'_> {
    fn varint(&mut self) -> Option<u64> {
        let (mut value, mut shift) = (0u64, 0);
        loop {
            let b = *self.data.get(self.at)?;
            self.at += 1;
            value |= u64::from(b & 0x7F) << shift;
            if b & 0x80 == 0 {
                return Some(value);
            }
            shift += 7;
            if shift > 56 {
                return None;
            }
        }
    }

    fn signed(&mut self) -> Option<i64> {
        let n = self.varint()?;
        Some((n >> 1) as i64 ^ -((n & 1) as i64))
    }

    fn layer(&mut self) -> Option<Vec<Path>> {
        let count = self.varint()? as usize;
        let mut paths = Vec::with_capacity(count.min(100_000));
        for _ in 0..count {
            let n = self.varint()? as usize;
            let (mut x, mut y) = (0i64, 0i64);
            let mut points = Vec::with_capacity(n.min(1_000_000));
            let mut lon_lat = Vec::with_capacity(n.min(1_000_000));
            let mut bounds = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
            for _ in 0..n {
                x += self.signed()?;
                y += self.signed()?;
                let p = world(x as f64 / 100.0, y as f64 / 100.0);
                lon_lat.push([x as f64 / 100.0, y as f64 / 100.0]);
                bounds = [bounds[0].min(p[0]), bounds[1].min(p[1]), bounds[2].max(p[0]), bounds[3].max(p[1])];
                points.push(p);
            }
            paths.push(Path { points, lon_lat, bounds });
        }
        Some(paths)
    }
}

/// Reads the packed map: "LMB1" and six layers.
pub fn decode(packed: &[u8]) -> Option<Basemap> {
    let data = miniz_oxide::inflate::decompress_to_vec(packed).ok()?;
    if !data.starts_with(b"LMB1") {
        return None;
    }
    let mut bytes = Bytes { data: &data, at: 4 };
    let mut scale = || Some(Scale { coast: bytes.layer()?, border: bytes.layer()?, lake: bytes.layer()? });
    let coarse = scale()?;
    let fine = scale()?;
    Some(Basemap { coarse, fine })
}

impl Scale {
    /// The same lines laid out on another projection. A polar map shows only the latitudes it reaches, so a line is cut
    /// where it leaves them.
    fn reproject(&self, proj: Projection) -> Scale {
        let (south, north) = proj.lat_range();
        let each = |paths: &[Path]| {
            let mut out = Vec::new();
            for path in paths {
                let mut run: Vec<P> = Vec::new();
                let mut finish = |run: &mut Vec<P>| {
                    if run.len() >= 2 {
                        let points = std::mem::take(run);
                        let mut bounds = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
                        for p in &points {
                            bounds = [bounds[0].min(p[0]), bounds[1].min(p[1]), bounds[2].max(p[0]), bounds[3].max(p[1])];
                        }
                        out.push(Path { points, lon_lat: Vec::new(), bounds });
                    }
                    run.clear();
                };
                for ll in &path.lon_lat {
                    if ll[1] < south || ll[1] > north {
                        finish(&mut run);
                    } else {
                        run.push(proj.world(ll[0], ll[1]));
                    }
                }
                finish(&mut run);
            }
            out
        };
        Scale { coast: each(&self.coast), border: each(&self.border), lake: each(&self.lake) }
    }
}

/// The base map on a projection: the Earth's own as packed, the polar ones laid out from it on first use, and none on
/// the Moon (Natural Earth is the Earth's).
pub fn basemap_for(proj: Projection) -> Option<&'static Basemap> {
    static POLAR: [OnceLock<Option<Basemap>>; 3] = [OnceLock::new(), OnceLock::new(), OnceLock::new()];
    let slot = match proj {
        Projection::Mercator => return basemap(),
        Projection::Moon => return None,
        Projection::Arctic => 0,
        Projection::ArcticEsri => 1,
        Projection::Antarctic => 2,
    };
    POLAR[slot].get_or_init(|| basemap().map(|m| Basemap { coarse: m.coarse.reproject(proj), fine: m.fine.reproject(proj) })).as_ref()
}

/// The base map, read on first use.
pub fn basemap() -> Option<&'static Basemap> {
    static MAP: OnceLock<Option<Basemap>> = OnceLock::new();
    MAP.get_or_init(|| decode(PACKED)).as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo_math::lon_lat;

    #[test]
    fn packed_map_reads() {
        let map = basemap().expect("the packed base map reads");
        assert!(map.coarse.coast.len() > 100 && map.fine.coast.len() > 1000);
        assert!(map.coarse.border.len() > 100 && map.fine.lake.len() > 100);
        assert!(PACKED.len() < 1_500_000);
    }

    #[test]
    fn coastline_is_where_the_world_is() {
        let map = basemap().unwrap();
        // Some coastline point close to the south of England, and none far into the Pacific's middle.
        let near = |lon: f64, lat: f64, degrees: f64| {
            map.coarse.coast.iter().flat_map(|p| p.points.iter()).any(|p| {
                let [l, a] = lon_lat(*p);
                (l - lon).abs() < degrees && (a - lat).abs() < degrees
            })
        };
        assert!(near(-1.5, 50.8, 1.5), "south coast of England");
        assert!(near(151.2, -33.9, 1.5), "Sydney");
        assert!(!near(-150.0, 0.0, 8.0), "mid Pacific");
        // Everything is on the Earth.
        for p in map.fine.coast.iter().flat_map(|p| p.points.iter()) {
            let [l, a] = lon_lat(*p);
            assert!((-180.5..=180.5).contains(&l) && (-90.0..=90.0).contains(&a));
        }
    }

    #[test]
    fn polar_maps_lay_the_coastlines_out_round_the_pole() {
        let arctic = basemap_for(Projection::Arctic).expect("laid out");
        assert!(arctic.coarse.coast.len() > 50);
        // Greenland's north is near the pole's square, Australia is cut away (it is south of 40 degrees south).
        let pole = Projection::Arctic.world(0.0, 90.0);
        let near = arctic.coarse.coast.iter().flat_map(|p| p.points.iter()).filter(|p| (p[0] - pole[0]).hypot(p[1] - pole[1]) < 0.06).count();
        assert!(near > 20, "{near}");
        for p in arctic.coarse.coast.iter().flat_map(|p| p.points.iter()) {
            let [_, lat] = Projection::Arctic.lon_lat(*p);
            assert!(lat >= -40.001, "{lat}");
        }
        let south = basemap_for(Projection::Antarctic).unwrap();
        assert!(south.coarse.coast.iter().flat_map(|p| p.points.iter()).any(|p| Projection::Antarctic.lon_lat(*p)[1] < -65.0), "Antarctica's coast is drawn");
        assert!(basemap_for(Projection::Moon).is_none());
    }

    #[test]
    fn bad_data_is_refused() {
        assert!(decode(b"").is_none());
        assert!(decode(&[1, 2, 3]).is_none());
        let junk = miniz_oxide::deflate::compress_to_vec(b"LMB1\x05", 6);
        assert!(decode(&junk).is_none());
    }
}
