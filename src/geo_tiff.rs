//! GeoTIFF as a picture laid on the map: the TIFF's pixels are read here (no outside decoder), and the tags that say
//! where the picture is (ModelPixelScale and ModelTiepoint, or ModelTransformation, and the GeoKeys that name the
//! coordinate system) place it. Read: strips and tiles; uncompressed, LZW, Deflate and PackBits; 8 and 16 bits and
//! floating point; grey, palette, RGB and RGBA. Placed: longitude and latitude, Web Mercator and the polar maps.
//! No window here.

use crate::geo_proj::Projection;
use crate::i18n::{tf, tr};

/// The most pixels read from one file.
const MOST_PIXELS: u64 = 120_000_000;
/// The longest side kept (a bigger picture is thinned to it).
const MOST_SIDE: usize = 4096;

/// The coordinate system of a picture's georeferencing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Crs {
    /// Longitude and latitude in degrees (EPSG:4326 and the other geographic systems, which differ by metres).
    Degrees,
    /// Metres of one of the maps.
    Metres(Projection),
}

/// A picture and where it is.
#[derive(Clone, Debug)]
pub struct GeoRaster {
    pub name: String,
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    pub crs: Crs,
    /// Pixel (column, row) to the system's x and y: x = a + col*b + row*c, y = d + col*e + row*f.
    pub transform: [f64; 6],
}

impl GeoRaster {
    /// The longitude and latitude at a place in the picture, in pixels (0, 0 is the top left corner).
    pub fn lon_lat(&self, col: f64, row: f64) -> [f64; 2] {
        let t = self.transform;
        let (x, y) = (t[0] + col * t[1] + row * t[2], t[3] + col * t[4] + row * t[5]);
        match self.crs {
            Crs::Degrees => [x, y],
            Crs::Metres(proj) => proj.lon_lat_of_metres([x, y]),
        }
    }

    /// The box of longitudes and latitudes the picture covers: west, south, east, north.
    pub fn bbox(&self) -> [f64; 4] {
        let (w, h) = (self.width as f64, self.height as f64);
        let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        for i in 0..=8 {
            for j in 0..=8 {
                let [lon, lat] = self.lon_lat(w * f64::from(i) / 8.0, h * f64::from(j) / 8.0);
                b = [b[0].min(lon), b[1].min(lat), b[2].max(lon), b[3].max(lat)];
            }
        }
        b
    }
}

fn bad() -> String {
    tr("That isn't a TIFF picture this can read.").to_string()
}

/// A TIFF's bytes and byte order.
struct Tiff<'a> {
    b: &'a [u8],
    le: bool,
}

#[derive(Clone, Debug, Default)]
struct Entry {
    kind: u16,
    count: usize,
    /// Where the values are in the file.
    at: usize,
}

impl Tiff<'_> {
    fn u16(&self, at: usize) -> Option<u16> {
        let s = self.b.get(at..at + 2)?;
        Some(if self.le { u16::from_le_bytes([s[0], s[1]]) } else { u16::from_be_bytes([s[0], s[1]]) })
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let s = self.b.get(at..at + 4)?;
        Some(if self.le { u32::from_le_bytes([s[0], s[1], s[2], s[3]]) } else { u32::from_be_bytes([s[0], s[1], s[2], s[3]]) })
    }

    fn u64(&self, at: usize) -> Option<u64> {
        let s: [u8; 8] = self.b.get(at..at + 8)?.try_into().ok()?;
        Some(if self.le { u64::from_le_bytes(s) } else { u64::from_be_bytes(s) })
    }

    fn f64(&self, at: usize) -> Option<f64> {
        self.u64(at).map(f64::from_bits)
    }

    /// The entries of the first image file directory, as (tag, entry).
    fn entries(&self) -> Option<Vec<(u16, Entry)>> {
        let first = self.u32(4)? as usize;
        let n = usize::from(self.u16(first)?);
        let mut out = Vec::new();
        for i in 0..n {
            let at = first + 2 + 12 * i;
            let (tag, kind, count) = (self.u16(at)?, self.u16(at + 2)?, self.u32(at + 4)? as usize);
            let size = match kind {
                1 | 2 | 6 | 7 => 1,
                3 | 8 => 2,
                4 | 9 | 11 => 4,
                5 | 10 | 12 => 8,
                _ => 1,
            };
            // Up to four bytes sit in the entry itself.
            let place = if size * count <= 4 { at + 8 } else { self.u32(at + 8)? as usize };
            out.push((tag, Entry { kind, count, at: place }));
        }
        Some(out)
    }

    fn value(&self, e: &Entry, i: usize) -> Option<u64> {
        match e.kind {
            3 => self.u16(e.at + 2 * i).map(u64::from),
            4 => self.u32(e.at + 4 * i).map(u64::from),
            1 | 2 | 7 => self.b.get(e.at + i).map(|v| u64::from(*v)),
            _ => None,
        }
    }

    fn values(&self, e: &Entry) -> Vec<u64> {
        (0..e.count.min(10_000_000)).filter_map(|i| self.value(e, i)).collect()
    }

    fn doubles(&self, e: &Entry) -> Vec<f64> {
        (0..e.count.min(1000)).filter_map(|i| self.f64(e.at + 8 * i)).collect()
    }
}

fn find(entries: &[(u16, Entry)], tag: u16) -> Option<&Entry> {
    entries.iter().find(|(t, _)| *t == tag).map(|(_, e)| e)
}

/// Whether bytes are a TIFF that says where on the Earth it is.
pub fn is_georeferenced(bytes: &[u8]) -> bool {
    let le = match bytes.get(..4) {
        Some(b"II*\0") => true,
        Some(b"MM\0*") => false,
        _ => return false,
    };
    let t = Tiff { b: bytes, le };
    t.entries().is_some_and(|e| find(&e, 34735).is_some() && (find(&e, 33550).is_some() || find(&e, 34264).is_some()))
}

/// TIFF's own LZW: codes of growing width, most significant bit first, with the code size going up one code early.
fn lzw(data: &[u8], expected: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(expected);
    let mut table: Vec<(usize, u8, usize)> = Vec::new(); // (previous code or usize::MAX, byte, length)
    let reset = |table: &mut Vec<(usize, u8, usize)>| {
        table.clear();
        for i in 0..256 {
            table.push((usize::MAX, i as u8, 1));
        }
        table.push((usize::MAX, 0, 0)); // clear
        table.push((usize::MAX, 0, 0)); // end
    };
    reset(&mut table);
    let (mut width, mut bits, mut have) = (9usize, 0u32, 0usize);
    let mut previous: Option<usize> = None;
    let emit = |table: &[(usize, u8, usize)], code: usize, out: &mut Vec<u8>| -> u8 {
        let start = out.len();
        let mut c = code;
        let len = table[code].2;
        out.resize(start + len, 0);
        let mut k = len;
        while c != usize::MAX && k > 0 {
            k -= 1;
            out[start + k] = table[c].1;
            c = table[c].0;
        }
        out[start]
    };
    for &byte in data {
        bits = (bits << 8) | u32::from(byte);
        have += 8;
        while have >= width {
            let code = ((bits >> (have - width)) & ((1 << width) - 1)) as usize;
            have -= width;
            bits &= (1u32 << have) - 1;
            match code {
                256 => {
                    reset(&mut table);
                    width = 9;
                    previous = None;
                }
                257 => return out,
                _ => {
                    match previous {
                        None => {
                            if code >= table.len() {
                                return out;
                            }
                            emit(&table, code, &mut out);
                        }
                        Some(p) => {
                            if code < table.len() {
                                let first = emit(&table, code, &mut out);
                                table.push((p, first, table[p].2 + 1));
                            } else if code == table.len() {
                                // The string being made is the previous one and its own first byte.
                                let mut first = p;
                                while table[first].0 != usize::MAX {
                                    first = table[first].0;
                                }
                                table.push((p, table[first].1, table[p].2 + 1));
                                emit(&table, code, &mut out);
                            } else {
                                return out;
                            }
                        }
                    }
                    previous = Some(code);
                    if table.len() + 1 >= 1 << width && width < 12 {
                        width += 1;
                    }
                }
            }
        }
        if out.len() >= expected {
            break;
        }
    }
    out
}

fn packbits(data: &[u8], expected: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(expected);
    let mut i = 0;
    while i < data.len() && out.len() < expected {
        let n = data[i] as i8;
        i += 1;
        if n >= 0 {
            let len = n as usize + 1;
            out.extend_from_slice(data.get(i..(i + len).min(data.len())).unwrap_or(&[]));
            i += len;
        } else if n != -128 {
            let len = (1 - i32::from(n)) as usize;
            if let Some(v) = data.get(i) {
                out.extend(std::iter::repeat_n(*v, len));
            }
            i += 1;
        }
    }
    out
}

/// One strip's or tile's bytes, undone from the compression and the predictor.
fn unpack(data: &[u8], compression: u64, expected: usize, predictor: u64, row_bytes: usize, bytes_per_sample: usize, samples: usize) -> Result<Vec<u8>, String> {
    let mut out = match compression {
        1 => data.to_vec(),
        5 => lzw(data, expected),
        8 | 32946 => miniz_oxide::inflate::decompress_to_vec_zlib(data).map_err(|_| bad())?,
        32773 => packbits(data, expected),
        other => return Err(tf!("This TIFF's compression (number {other}) isn't read.")),
    };
    if predictor == 2 && row_bytes > 0 {
        // Each value is stored as the change from the one before it in its row.
        for row in out.chunks_mut(row_bytes) {
            if bytes_per_sample == 1 {
                for i in samples..row.len() {
                    row[i] = row[i].wrapping_add(row[i - samples]);
                }
            } else if bytes_per_sample == 2 {
                // Both byte orders are fixed up by the caller's reading; here the values are added as stored.
                // (Little-endian files only: big-endian 16-bit predictors are rare and are left as they are.)
                for i in (samples * 2..row.len().saturating_sub(1)).step_by(2) {
                    let (a, b) = (u16::from_le_bytes([row[i], row[i + 1]]), u16::from_le_bytes([row[i - samples * 2], row[i - samples * 2 + 1]]));
                    let s = a.wrapping_add(b).to_le_bytes();
                    row[i] = s[0];
                    row[i + 1] = s[1];
                }
            }
        }
    } else if predictor == 3 {
        return Err(tr("This TIFF uses the floating point predictor, which isn't read.").to_string());
    }
    Ok(out)
}

/// The EPSG codes in the GeoKey directory: (geographic type, projected type, model type, raster type).
fn geo_keys(t: &Tiff, entries: &[(u16, Entry)]) -> (u64, u64, u64, u64) {
    let (mut geographic, mut projected, mut model, mut raster) = (0, 0, 0, 1);
    if let Some(dir) = find(entries, 34735) {
        let v = t.values(dir);
        for k in v.chunks(4).skip(1) {
            if let [id, location, _count, value] = k[..] {
                if location != 0 {
                    continue;
                }
                match id {
                    1024 => model = value,
                    1025 => raster = value,
                    2048 => geographic = value,
                    3072 => projected = value,
                    _ => {}
                }
            }
        }
    }
    (geographic, projected, model, raster)
}

/// A GeoTIFF as a picture with its place. Errors say what isn't supported.
pub fn read(name: &str, bytes: &[u8]) -> Result<GeoRaster, String> {
    let le = match bytes.get(..4) {
        Some(b"II*\0") => true,
        Some(b"MM\0*") => false,
        _ => return Err(bad()),
    };
    let t = Tiff { b: bytes, le };
    let entries = t.entries().ok_or_else(bad)?;
    let one = |tag: u16, default: u64| find(&entries, tag).and_then(|e| t.value(e, 0)).unwrap_or(default);
    let (width, height) = (one(256, 0), one(257, 0));
    if width == 0 || height == 0 || width * height > MOST_PIXELS {
        return Err(tr("This picture is too big, or has no size.").to_string());
    }
    let (w, h) = (width as usize, height as usize);
    let bits = find(&entries, 258).map_or(1, |e| t.value(e, 0).unwrap_or(1)) as usize;
    let samples = one(277, 1) as usize;
    let (compression, photometric, planar, predictor, format) = (one(259, 1), one(262, 1), one(284, 1), one(317, 1), one(339, 1));
    if planar != 1 && samples > 1 {
        return Err(tr("This TIFF keeps its colours in separate planes, which isn't read.").to_string());
    }
    if !matches!((bits, format), (8, 1) | (8, 2) | (16, 1) | (16, 2) | (32, 3) | (32, 1) | (32, 2) | (64, 3)) {
        return Err(tf!("This TIFF has {bits} bits to a value, which isn't read."));
    }
    if predictor == 2 && !le && bits == 16 {
        return Err(tr("This TIFF is big-endian with 16-bit differences, which isn't read.").to_string());
    }
    let bytes_per_sample = bits / 8;
    let pixel_bytes = bytes_per_sample * samples;

    // The chunks the picture is in: strips (full width) or tiles.
    let tiled = find(&entries, 322).is_some();
    let (offsets, counts) = if tiled { (find(&entries, 324), find(&entries, 325)) } else { (find(&entries, 273), find(&entries, 279)) };
    let (offsets, counts) = (t.values(offsets.ok_or_else(bad)?), t.values(counts.ok_or_else(bad)?));
    let (cw, ch) = if tiled { (one(322, 0) as usize, one(323, 0) as usize) } else { (w, one(278, h as u64).min(h as u64).max(1) as usize) };
    if cw == 0 || ch == 0 {
        return Err(bad());
    }
    let across = w.div_ceil(cw);
    let mut raw = vec![0u8; w * h * pixel_bytes];
    for (n, (&off, &len)) in offsets.iter().zip(&counts).enumerate() {
        let data = bytes.get(off as usize..(off + len) as usize).ok_or_else(bad)?;
        let (col0, row0) = if tiled { ((n % across) * cw, (n / across) * ch) } else { (0, n * ch) };
        if row0 >= h || col0 >= w {
            continue;
        }
        let chunk_rows = ch;
        let row_bytes = cw * pixel_bytes;
        let mut pixels = unpack(data, compression, row_bytes * chunk_rows, predictor, row_bytes, bytes_per_sample, samples)?;
        if !le && bytes_per_sample > 1 {
            for v in pixels.chunks_mut(bytes_per_sample) {
                v.reverse();
            }
        }
        for r in 0..chunk_rows.min(h - row0) {
            let from = r * row_bytes;
            let n_px = cw.min(w - col0);
            let Some(src) = pixels.get(from..from + n_px * pixel_bytes) else { break };
            let to = ((row0 + r) * w + col0) * pixel_bytes;
            raw[to..to + n_px * pixel_bytes].copy_from_slice(src);
        }
    }

    // To the picture's own look: up to MOST_SIDE pixels on a side.
    let step = w.max(h).div_ceil(MOST_SIDE).max(1);
    let (ow, oh) = (w.div_ceil(step), h.div_ceil(step));
    let value = |px: usize, s: usize| -> f64 {
        let at = px * pixel_bytes + s * bytes_per_sample;
        match (bits, format) {
            (8, _) => f64::from(raw[at]),
            (16, 2) => f64::from(i16::from_le_bytes([raw[at], raw[at + 1]])),
            (16, _) => f64::from(u16::from_le_bytes([raw[at], raw[at + 1]])),
            (32, 3) => f64::from(f32::from_le_bytes([raw[at], raw[at + 1], raw[at + 2], raw[at + 3]])),
            (32, 2) => f64::from(i32::from_le_bytes([raw[at], raw[at + 1], raw[at + 2], raw[at + 3]])),
            (32, _) => f64::from(u32::from_le_bytes([raw[at], raw[at + 1], raw[at + 2], raw[at + 3]])),
            _ => f64::from_le_bytes(raw[at..at + 8].try_into().unwrap_or([0; 8])),
        }
    };
    let nodata = find(&entries, 42113).and_then(|e| {
        let text: String = (0..e.count).filter_map(|i| t.value(e, i)).take_while(|c| *c != 0).map(|c| c as u8 as char).collect();
        text.trim().parse::<f64>().ok()
    });
    let mut rgba = vec![255u8; ow * oh * 4];
    // A range for values that aren't a byte: the data's own.
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    if bits != 8 && (samples == 1 || photometric == 1) {
        for y in (0..h).step_by(step) {
            for x in (0..w).step_by(step) {
                let v = value(y * w + x, 0);
                if v.is_finite() && Some(v) != nodata && v.abs() < 3.0e38 {
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
        }
    }
    let colormap: Option<Vec<u64>> = if photometric == 3 { find(&entries, 320).map(|e| t.values(e)) } else { None };
    for oy in 0..oh {
        for ox in 0..ow {
            let px = (oy * step) * w + ox * step;
            let out = &mut rgba[(oy * ow + ox) * 4..(oy * ow + ox) * 4 + 4];
            if samples >= 3 && photometric == 2 {
                let scale = if bits == 16 { 1.0 / 257.0 } else { 1.0 };
                for (c, o) in out.iter_mut().take(3).enumerate() {
                    *o = (value(px, c) * scale).clamp(0.0, 255.0) as u8;
                }
                if samples >= 4 {
                    out[3] = (value(px, 3) * scale).clamp(0.0, 255.0) as u8;
                }
            } else if let Some(map) = &colormap {
                let i = value(px, 0) as usize;
                let n = 1 << bits;
                for (c, o) in out.iter_mut().take(3).enumerate() {
                    *o = (map.get(c * n + i).copied().unwrap_or(0) >> 8) as u8;
                }
            } else {
                let v = value(px, 0);
                let grey = if bits == 8 {
                    v
                } else if hi > lo {
                    (v - lo) / (hi - lo) * 255.0
                } else {
                    v
                };
                let grey = if photometric == 0 { 255.0 - grey } else { grey };
                let empty = Some(v) == nodata || !v.is_finite();
                let g = grey.clamp(0.0, 255.0) as u8;
                out[..3].copy_from_slice(&[g, g, g]);
                if empty {
                    out[3] = 0;
                }
            }
        }
    }

    // Where it is.
    let (geographic, projected, model, raster_type) = geo_keys(&t, &entries);
    let crs = if projected == 3857 || projected == 900_913 || projected == 3785 {
        Crs::Metres(Projection::Mercator)
    } else if let Some(p) = [(3995, Projection::Arctic), (5936, Projection::ArcticEsri), (3031, Projection::Antarctic)].iter().find(|(c, _)| *c == projected).map(|(_, p)| *p) {
        Crs::Metres(p)
    } else if model == 2 || (projected == 0 && geographic != 0 && geographic != 32767) {
        Crs::Degrees
    } else {
        let code = if projected != 0 { projected } else { geographic };
        return Err(tf!("This picture is placed in EPSG:{code}, which the map can't lay out yet. Longitude and latitude, Web Mercator and the polar maps (EPSG:3995, 3031 and 5936) can."));
    };
    let mut transform = if let Some(m) = find(&entries, 34264).map(|e| t.doubles(e)).filter(|m| m.len() >= 8) {
        [m[3], m[0], m[1], m[7], m[4], m[5]]
    } else {
        let scale = find(&entries, 33550).map(|e| t.doubles(e)).filter(|s| s.len() >= 2).ok_or_else(|| tr("This TIFF says nothing of where it is.").to_string())?;
        let tie = find(&entries, 33922).map(|e| t.doubles(e)).filter(|p| p.len() >= 6).ok_or_else(|| tr("This TIFF says nothing of where it is.").to_string())?;
        // The tiepoint pins pixel (i, j) to (x, y); y runs the other way to the rows.
        [tie[3] - tie[0] * scale[0], scale[0], 0.0, tie[4] + tie[1] * scale[1], 0.0, -scale[1]]
    };
    // A value that is a point rather than an area sits on the pixel's middle.
    if raster_type == 2 {
        transform[0] -= 0.5 * (transform[1] + transform[2]);
        transform[3] -= 0.5 * (transform[4] + transform[5]);
    }
    // The picture was thinned: its pixels are bigger by the step.
    let k = step as f64;
    transform = [transform[0], transform[1] * k, transform[2] * k, transform[3], transform[4] * k, transform[5] * k];
    Ok(GeoRaster { name: name.to_string(), width: ow, height: oh, rgba, crs, transform })
}

#[cfg(test)]
#[path = "geo_tiff_tests.rs"]
mod tests;
