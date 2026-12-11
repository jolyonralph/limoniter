//! OpenStreetMap raster tiles under the GeoJSON map, kept strictly to the tile usage policy
//! (operations.osmfoundation.org/policies/tiles/): a User-Agent that names Limoniter, its version and website;
//! tiles kept on disk for at least 7 days, longer if the server says so, and asked for again with their ETag
//! when they've expired; only the tiles on screen, two at a time, never ahead; and the credit shown on the map.
//!
//! Nothing here runs unless the setting is on, and the fetching goes through the `Fetch` trait, so tests use a
//! fake and never touch the network. No window here.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// What the tile server is told we are: the program, its version and its website, nothing about the person.
pub const USER_AGENT: &str = concat!("Limoniter/", env!("CARGO_PKG_VERSION"), " (text editor; https://limoniter.com)");
/// The policy's least time to keep a tile before asking again.
pub const MIN_KEEP_SECS: u64 = 7 * 24 * 3600;
/// How many tiles are asked for at once (the policy's limit is 2 connections).
pub const MAX_AT_ONCE: usize = 2;
/// How long a tile that couldn't be fetched is left alone before trying again.
pub const RETRY_AFTER: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TileId {
    pub z: u32,
    pub x: u32,
    pub y: u32,
}

/// A tile of one layer (layers are in `geo_layers`; their ids name the cache folders).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TileKey {
    pub layer: &'static str,
    pub id: TileId,
}

/// The tiles that show any of the view: `centre` is a place in the world square, `width` and `height` are in pixels
/// of the map at this zoom (256 to a tile at zoom 0, doubling each zoom). Their zoom is the whole zoom below, since
/// that's what a layer has; the caller scales them. `max_zoom` is the layer's deepest zoom (past it the tiles are
/// stretched) and `bounds` (west, south, east, north) where it has any tiles at all.
#[cfg(test)]
pub fn visible_tiles(zoom: f64, centre: [f64; 2], width: f64, height: f64, max_zoom: u32, bounds: Option<[f64; 4]>) -> Vec<TileId> {
    let mut seen = HashSet::new();
    visible_placed(zoom, centre, width, height, max_zoom, bounds).into_iter().map(|(id, _)| id).filter(|id| seen.insert(*id)).collect()
}

/// Whether a tile reaches into `bounds` (west, south, east, north, degrees).
pub fn tile_in_bounds(id: TileId, bounds: [f64; 4]) -> bool {
    let n = 2f64.powi(id.z as i32);
    let [west, north] = crate::geo_math::lon_lat([f64::from(id.x) / n, f64::from(id.y) / n]);
    let [east, south] = crate::geo_math::lon_lat([f64::from(id.x + 1) / n, f64::from(id.y + 1) / n]);
    east >= bounds[0] && west <= bounds[2] && north >= bounds[1] && south <= bounds[3]
}

/// As `visible_tiles`, each with the column it is drawn in (which runs on past the world's edge, where it repeats).
#[cfg(test)]
pub fn visible_placed(zoom: f64, centre: [f64; 2], width: f64, height: f64, max_zoom: u32, bounds: Option<[f64; 4]>) -> Vec<(TileId, i64)> {
    visible_placed_in(zoom, centre, width, height, max_zoom, bounds, true)
}

/// As `visible_placed`; `wrap` is whether the world repeats sideways (Mercator maps do, polar ones don't: past the
/// edge of the square there is nothing).
pub fn visible_placed_in(zoom: f64, centre: [f64; 2], width: f64, height: f64, max_zoom: u32, bounds: Option<[f64; 4]>, wrap: bool) -> Vec<(TileId, i64)> {
    let z = (zoom.floor().max(0.0) as u32).min(max_zoom);
    let n = 2f64.powi(z as i32);
    // The view in tile units at that zoom.
    let scale = 2f64.powf(zoom - f64::from(z)) * 256.0;
    let (half_w, half_h) = (width / scale / 2.0, height / scale / 2.0);
    let (cx, cy) = (centre[0] * n, centre[1] * n);
    let (mut x0, mut x1) = ((cx - half_w).floor(), (cx + half_w).floor());
    if !wrap {
        (x0, x1) = (x0.max(0.0), x1.min(n - 1.0));
    }
    let (y0, y1) = ((cy - half_h).floor().max(0.0), (cy + half_h).floor().min(n - 1.0));
    let mut out = Vec::new();
    let mut y = y0;
    while y <= y1 && out.len() < 64 {
        let mut x = x0;
        while x <= x1 && out.len() < 64 {
            let id = TileId { z, x: x.rem_euclid(n) as u32, y: y as u32 };
            if bounds.is_none_or(|b| tile_in_bounds(id, b)) {
                out.push((id, x as i64));
            }
            x += 1.0;
        }
        y += 1.0;
    }
    out
}

/// What a server said to a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Tile { bytes: Vec<u8>, cache_control: Option<String>, etag: Option<String> },
    /// 304: what's kept is still good.
    NotModified { cache_control: Option<String> },
}

/// Asking a server for a tile. The real one is `HttpFetch`; tests use their own.
pub trait Fetch: Send + Sync {
    fn get(&self, url: &str, user_agent: &str, etag: Option<&str>) -> Result<Reply, String>;
}

/// The real thing, over ureq (as the rest of Limoniter fetches).
pub struct HttpFetch;

impl Fetch for HttpFetch {
    fn get(&self, url: &str, user_agent: &str, etag: Option<&str>) -> Result<Reply, String> {
        use std::io::Read;
        let config = ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(Duration::from_secs(15))).build();
        let agent = ureq::Agent::new_with_config(config);
        let mut request = agent.get(url).header("User-Agent", user_agent);
        if let Some(etag) = etag {
            request = request.header("If-None-Match", etag);
        }
        let response = request.call().map_err(|e| e.to_string())?;
        let header = |name: &str| response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
        let (cache_control, etag) = (header("cache-control"), header("etag"));
        match response.status().as_u16() {
            304 => Ok(Reply::NotModified { cache_control }),
            200 => {
                let mut bytes = Vec::new();
                response.into_body().into_reader().take(2 << 20).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
                Ok(Reply::Tile { bytes, cache_control, etag })
            }
            other => Err(format!("HTTP {other}")),
        }
    }
}

/// When a tile fetched `now` is to be asked for again: the server's max-age if it's longer than 7 days, else 7 days.
pub fn expiry(now: u64, cache_control: Option<&str>) -> u64 {
    let max_age = cache_control
        .and_then(|c| c.split(',').filter_map(|part| part.trim().strip_prefix("max-age=")).find_map(|v| v.trim().parse::<u64>().ok()))
        .unwrap_or(0);
    now + max_age.max(MIN_KEEP_SECS)
}

pub fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// What the disk has for a tile.
#[derive(Debug, PartialEq, Eq)]
pub enum Kept {
    Fresh(Vec<u8>),
    /// Past its expiry: usable meanwhile, and asked about again with this ETag.
    Stale(Vec<u8>, Option<String>),
    Nothing,
}

/// Tiles kept in a folder: `layer/z/x/y.tile` and `layer/z/x/y.meta` (the expiry and ETag).
#[derive(Clone)]
pub struct Cache {
    pub folder: PathBuf,
}

impl Cache {
    fn paths(&self, key: TileKey) -> (PathBuf, PathBuf) {
        let id = key.id;
        let base = self.folder.join(key.layer).join(id.z.to_string()).join(id.x.to_string());
        (base.join(format!("{}.tile", id.y)), base.join(format!("{}.meta", id.y)))
    }

    pub fn load(&self, id: TileKey, now: u64) -> Kept {
        let (png, meta) = self.paths(id);
        let Ok(bytes) = std::fs::read(&png) else { return Kept::Nothing };
        let text = std::fs::read_to_string(&meta).unwrap_or_default();
        let field = |key: &str| text.lines().find_map(|l| l.strip_prefix(key)).map(str::to_string);
        let expires = field("expires=").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        if now < expires { Kept::Fresh(bytes) } else { Kept::Stale(bytes, field("etag=")) }
    }

    pub fn store(&self, id: TileKey, bytes: &[u8], etag: Option<&str>, expires: u64) -> std::io::Result<()> {
        let (png, meta) = self.paths(id);
        if let Some(dir) = png.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&png, bytes)?;
        std::fs::write(&meta, format!("expires={expires}\n{}", etag.map(|e| format!("etag={e}\n")).unwrap_or_default()))
    }

    /// Only the expiry changes (a 304).
    pub fn renew(&self, id: TileKey, expires: u64, etag: Option<&str>) {
        let (_, meta) = self.paths(id);
        let _ = std::fs::write(meta, format!("expires={expires}\n{}", etag.map(|e| format!("etag={e}\n")).unwrap_or_default()));
    }
}

#[derive(Default)]
struct Shared {
    inflight: HashSet<TileKey>,
    failed: HashMap<TileKey, std::time::Instant>,
    ready: Vec<(TileKey, Vec<u8>)>,
}

/// Gets tiles on background threads, from the disk if it can and the network if it must.
pub struct Loader {
    fetch: Arc<dyn Fetch>,
    cache: Cache,
    shared: Arc<Mutex<Shared>>,
    clock: fn() -> u64,
}

impl Loader {
    pub fn new(fetch: Arc<dyn Fetch>, folder: &Path) -> Self {
        Self::with_clock(fetch, folder, now_secs)
    }

    pub fn with_clock(fetch: Arc<dyn Fetch>, folder: &Path, clock: fn() -> u64) -> Self {
        Loader { fetch, cache: Cache { folder: folder.to_path_buf() }, shared: Arc::new(Mutex::new(Shared::default())), clock }
    }

    fn lock(shared: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
        shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Whether anything is being fetched or waiting to be shown.
    pub fn busy(&self) -> bool {
        let s = Self::lock(&self.shared);
        !s.inflight.is_empty() || !s.ready.is_empty()
    }

    /// Asks for a tile (`url` is where the layer says it is), unless it's already on its way, failed lately or two are already being fetched.
    /// Whatever the disk has is passed to `take_ready` at once, whether or not it needs fetching again.
    pub fn request(&self, id: TileKey, url: String) {
        {
            let mut s = Self::lock(&self.shared);
            if s.inflight.contains(&id) || s.inflight.len() >= MAX_AT_ONCE || s.failed.get(&id).is_some_and(|t| t.elapsed() < RETRY_AFTER) {
                return;
            }
            s.inflight.insert(id);
        }
        let (fetch, cache, shared, clock) = (self.fetch.clone(), self.cache.clone(), self.shared.clone(), self.clock);
        std::thread::spawn(move || {
            let now = clock();
            let mut etag = None;
            let mut have = false;
            match cache.load(id, now) {
                Kept::Fresh(bytes) => {
                    let mut s = Self::lock(&shared);
                    s.inflight.remove(&id);
                    s.ready.push((id, bytes));
                    return;
                }
                Kept::Stale(bytes, tag) => {
                    etag = tag;
                    have = true;
                    Self::lock(&shared).ready.push((id, bytes));
                }
                Kept::Nothing => {}
            }
            let result = fetch.get(&url, USER_AGENT, etag.as_deref().filter(|_| have));
            let mut s = Self::lock(&shared);
            s.inflight.remove(&id);
            match result {
                Ok(Reply::Tile { bytes, cache_control, etag }) => {
                    let _ = cache.store(id, &bytes, etag.as_deref(), expiry(now, cache_control.as_deref()));
                    s.ready.push((id, bytes));
                }
                Ok(Reply::NotModified { cache_control }) => cache.renew(id, expiry(now, cache_control.as_deref()), etag.as_deref()),
                Err(_) => {
                    s.failed.insert(id, std::time::Instant::now());
                }
            }
        });
    }

    /// The tiles that have arrived since last asked.
    pub fn take_ready(&self) -> Vec<(TileKey, Vec<u8>)> {
        std::mem::take(&mut Self::lock(&self.shared).ready)
    }

    /// Whether a tile is known not to be coming, for now.
    pub fn failed_lately(&self, id: TileKey) -> bool {
        Self::lock(&self.shared).failed.get(&id).is_some_and(|t| t.elapsed() < RETRY_AFTER)
    }
}

/// A PNG or JPEG tile as width, height and RGBA bytes.
pub fn decode_tile(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    if bytes.starts_with(&[0xFF, 0xD8]) { decode_jpeg(bytes) } else { decode_png(bytes) }
}

fn decode_jpeg(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let rgba = decoder.decode().ok()?;
    let (w, h) = decoder.dimensions()?;
    (w > 0 && h > 0 && w <= 1024 && h <= 1024 && rgba.len() >= w * h * 4).then(|| (w, h, rgba[..w * h * 4].to_vec()))
}

/// A PNG tile as width, height and RGBA bytes.
pub fn decode_png(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buffer).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    if w == 0 || h == 0 || w > 1024 || h > 1024 {
        return None;
    }
    let data = &buffer[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => data.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => data.chunks(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|g| [*g, *g, *g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    (rgba.len() == w * h * 4).then_some((w, h, rgba))
}

#[cfg(test)]
#[path = "geo_tiles_tests.rs"]
mod tests;
