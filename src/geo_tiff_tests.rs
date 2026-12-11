use super::*;

struct Spec {
    width: u32,
    height: u32,
    samples: u16,
    bits: u16,
    format: u16,
    photometric: u16,
    compression: u16,
    predictor: u16,
    /// The pixel bytes, row after row.
    pixels: Vec<u8>,
    /// Tile width and height; None for one strip.
    tile: Option<(u32, u32)>,
    keys: Vec<(u16, u16)>,
    scale: Option<[f64; 3]>,
    tiepoint: Option<[f64; 6]>,
    nodata: Option<&'static str>,
}

fn spec() -> Spec {
    Spec { width: 4, height: 2, samples: 3, bits: 8, format: 1, photometric: 2, compression: 1, predictor: 1, pixels: Vec::new(), tile: None, keys: vec![(1024, 2), (2048, 4326)], scale: Some([0.5, 0.5, 0.0]), tiepoint: Some([0.0, 0.0, 0.0, 10.0, 50.0, 0.0]), nodata: None }
}

fn rgb_pixels() -> Vec<u8> {
    // Row 0: red, green, blue, white. Row 1: black, grey, yellow, cyan.
    vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 0, 0, 0, 128, 128, 128, 255, 255, 0, 0, 255, 255]
}

fn lzw_encode(data: &[u8]) -> Vec<u8> {
    // TIFF's LZW: 9-bit codes to start, clear code first, early change.
    let mut out: Vec<u8> = Vec::new();
    let (mut acc, mut nbits) = (0u32, 0u32);
    let mut put = |code: u32, width: u32, out: &mut Vec<u8>| {
        acc = (acc << width) | code;
        nbits += width;
        while nbits >= 8 {
            out.push((acc >> (nbits - 8)) as u8);
            nbits -= 8;
            acc &= (1 << nbits) - 1;
        }
    };
    let mut table: std::collections::HashMap<Vec<u8>, u32> = std::collections::HashMap::new();
    let reset = |t: &mut std::collections::HashMap<Vec<u8>, u32>| {
        t.clear();
        for i in 0..256u32 {
            t.insert(vec![i as u8], i);
        }
    };
    reset(&mut table);
    let (mut next, mut width) = (258u32, 9u32);
    put(256, width, &mut out);
    let mut current: Vec<u8> = Vec::new();
    for &b in data {
        let mut trial = current.clone();
        trial.push(b);
        if table.contains_key(&trial) {
            current = trial;
        } else {
            put(table[&current], width, &mut out);
            table.insert(trial, next);
            next += 1;
            if next >= 1 << width && width < 12 {
                width += 1;
            }
            if next >= 4093 {
                put(256, width, &mut out);
                reset(&mut table);
                next = 258;
                width = 9;
            }
            current = vec![b];
        }
    }
    if !current.is_empty() {
        put(table[&current], width, &mut out);
        next += 1;
        if next >= 1 << width && width < 12 {
            width += 1;
        }
    }
    put(257, width, &mut out);
    if nbits > 0 {
        out.push((acc << (8 - nbits)) as u8);
    }
    out
}

fn packbits_encode(data: &[u8]) -> Vec<u8> {
    // Literal runs only, which is valid PackBits; the repeats are exercised in a separate test.
    let mut out = Vec::new();
    for chunk in data.chunks(128) {
        out.push((chunk.len() - 1) as u8);
        out.extend(chunk);
    }
    out
}

/// A little-endian TIFF of the spec.
fn make(s: &Spec) -> Vec<u8> {
    let bytes_per_pixel = usize::from(s.samples) * usize::from(s.bits) / 8;
    let (tw, th) = s.tile.unwrap_or((s.width, s.height));
    let across = s.width.div_ceil(tw);
    let down = s.height.div_ceil(th);
    // Cut the picture into its strips or tiles.
    let mut chunks: Vec<Vec<u8>> = Vec::new();
    for ty in 0..down {
        for tx in 0..across {
            let mut raw = Vec::new();
            for y in 0..th {
                for x in 0..tw {
                    let (px, py) = (tx * tw + x, ty * th + y);
                    if px < s.width && py < s.height {
                        let at = (py * s.width + px) as usize * bytes_per_pixel;
                        raw.extend(&s.pixels[at..at + bytes_per_pixel]);
                    } else {
                        raw.extend(vec![0; bytes_per_pixel]);
                    }
                }
            }
            if s.predictor == 2 {
                let row = tw as usize * bytes_per_pixel;
                for r in raw.chunks_mut(row) {
                    for i in (usize::from(s.samples)..r.len()).rev() {
                        r[i] = r[i].wrapping_sub(r[i - usize::from(s.samples)]);
                    }
                }
            }
            chunks.push(match s.compression {
                8 => miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6),
                5 => lzw_encode(&raw),
                32773 => packbits_encode(&raw),
                _ => raw,
            });
        }
    }
    let mut data: Vec<u8> = Vec::new();
    let mut entries: Vec<(u16, u16, u32, Vec<u8>)> = Vec::new(); // tag, type, count, value bytes
    let short = |v: u16| v.to_le_bytes().to_vec();
    let long = |v: u32| v.to_le_bytes().to_vec();
    entries.push((256, 4, 1, long(s.width)));
    entries.push((257, 4, 1, long(s.height)));
    entries.push((258, 3, u32::from(s.samples), (0..s.samples).flat_map(|_| s.bits.to_le_bytes()).collect()));
    entries.push((259, 3, 1, short(s.compression)));
    entries.push((262, 3, 1, short(s.photometric)));
    entries.push((277, 3, 1, short(s.samples)));
    if s.predictor != 1 {
        entries.push((317, 3, 1, short(s.predictor)));
    }
    if s.format != 1 {
        entries.push((339, 3, 1, short(s.format)));
    }
    if let Some((w, h)) = s.tile {
        entries.push((322, 4, 1, long(w)));
        entries.push((323, 4, 1, long(h)));
    } else {
        entries.push((278, 4, 1, long(s.height)));
    }
    let mut keydir: Vec<u16> = vec![1, 1, 0, s.keys.len() as u16];
    for (k, v) in &s.keys {
        keydir.extend([*k, 0, 1, *v]);
    }
    entries.push((34735, 3, keydir.len() as u32, keydir.iter().flat_map(|v| v.to_le_bytes()).collect()));
    if let Some(sc) = s.scale {
        entries.push((33550, 12, 3, sc.iter().flat_map(|v| v.to_le_bytes()).collect()));
    }
    if let Some(tp) = s.tiepoint {
        entries.push((33922, 12, 6, tp.iter().flat_map(|v| v.to_le_bytes()).collect()));
    }
    if let Some(n) = s.nodata {
        let mut v = n.as_bytes().to_vec();
        v.push(0);
        entries.push((42113, 2, v.len() as u32, v));
    }
    // Where things go: header (8), the picture's chunks, the big values, then the directory.
    let mut at = 8usize;
    let mut offsets = Vec::new();
    for c in &chunks {
        offsets.push(at as u32);
        data.extend(c);
        at += c.len();
    }
    entries.push((if s.tile.is_some() { 324 } else { 273 }, 4, chunks.len() as u32, offsets.iter().flat_map(|o| o.to_le_bytes()).collect()));
    entries.push((if s.tile.is_some() { 325 } else { 279 }, 4, chunks.len() as u32, chunks.iter().flat_map(|c| (c.len() as u32).to_le_bytes()).collect()));
    entries.sort_by_key(|e| e.0);
    let mut table = Vec::new();
    for (tag, kind, count, value) in &entries {
        table.extend(tag.to_le_bytes());
        table.extend(kind.to_le_bytes());
        table.extend(count.to_le_bytes());
        if value.len() <= 4 {
            let mut v = value.clone();
            v.resize(4, 0);
            table.extend(v);
        } else {
            table.extend(((8 + data.len()) as u32).to_le_bytes());
            data.extend(value);
        }
    }
    let ifd = 8 + data.len();
    let mut out = b"II*\0".to_vec();
    out.extend((ifd as u32).to_le_bytes());
    out.extend(&data);
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend(table);
    out.extend(0u32.to_le_bytes());
    out
}

fn rgb_spec() -> Spec {
    Spec { pixels: rgb_pixels(), ..spec() }
}

fn pixel(r: &GeoRaster, x: usize, y: usize) -> [u8; 4] {
    let at = (y * r.width + x) * 4;
    [r.rgba[at], r.rgba[at + 1], r.rgba[at + 2], r.rgba[at + 3]]
}

#[test]
fn a_picture_in_degrees_is_placed_by_its_tiepoint_and_scale() {
    let r = read("map", &make(&rgb_spec())).unwrap();
    assert_eq!((r.width, r.height), (4, 2));
    assert_eq!(r.crs, Crs::Degrees);
    assert_eq!(r.lon_lat(0.0, 0.0), [10.0, 50.0], "the top left corner");
    assert_eq!(r.lon_lat(4.0, 2.0), [12.0, 49.0], "the bottom right corner: north is up, so latitude falls with the rows");
    assert_eq!(r.bbox(), [10.0, 49.0, 12.0, 50.0]);
    assert_eq!(pixel(&r, 0, 0), [255, 0, 0, 255]);
    assert_eq!(pixel(&r, 3, 1), [0, 255, 255, 255]);
    assert!(is_georeferenced(&make(&rgb_spec())));
}

#[test]
fn every_compression_gives_the_same_picture() {
    let plain = read("p", &make(&rgb_spec())).unwrap();
    for compression in [8, 5, 32773] {
        let r = read("c", &make(&Spec { compression, ..rgb_spec() })).unwrap_or_else(|e| panic!("{compression}: {e}"));
        assert_eq!(r.rgba, plain.rgba, "compression {compression}");
    }
    // The predictor makes each value the change from its neighbour, and it's undone.
    let r = read("d", &make(&Spec { compression: 8, predictor: 2, ..rgb_spec() })).unwrap();
    assert_eq!(r.rgba, plain.rgba);
    // LZW with enough bytes to grow its codes past 9 bits.
    let big: Vec<u8> = (0..60 * 40 * 3).map(|i| ((i * 7 + i / 5) % 251) as u8).collect();
    let (w, h) = (60u32, 40u32);
    let a = read("a", &make(&Spec { width: w, height: h, pixels: big.clone(), ..spec() })).unwrap();
    let b = read("b", &make(&Spec { width: w, height: h, pixels: big, compression: 5, ..spec() })).unwrap();
    assert_eq!(a.rgba, b.rgba, "LZW with long codes");
}

#[test]
fn packbits_repeats_and_literals() {
    assert_eq!(packbits(&[0xFD, 7, 1, 1, 2, 0x80, 9], 6), [7, 7, 7, 7, 1, 2]);
}

#[test]
fn tiles_are_put_back_in_place_and_edges_are_cut() {
    let plain = read("p", &make(&rgb_spec())).unwrap();
    let tiled = read("t", &make(&Spec { tile: Some((3, 2)), ..rgb_spec() })).unwrap();
    assert_eq!(tiled.rgba, plain.rgba, "a tile that runs past the edge is cut");
    let tiled = read("t", &make(&Spec { tile: Some((2, 1)), compression: 8, ..rgb_spec() })).unwrap();
    assert_eq!(tiled.rgba, plain.rgba);
}

#[test]
fn web_mercator_metres_and_the_polar_maps_are_placed_in_their_own_systems() {
    let half = std::f64::consts::PI * 6_378_137.0;
    let mercator = Spec { keys: vec![(1024, 1), (3072, 3857)], scale: Some([half / 2.0, half / 2.0, 0.0]), tiepoint: Some([0.0, 0.0, 0.0, 0.0, half / 2.0, 0.0]), ..rgb_spec() };
    let r = read("m", &make(&mercator)).unwrap();
    assert_eq!(r.crs, Crs::Metres(Projection::Mercator));
    let [lon, lat] = r.lon_lat(0.0, 0.0);
    assert!(lon.abs() < 1e-9 && (lat - 66.513_260_443_111_86).abs() < 1e-6, "{lon} {lat}");
    let [lon, _] = r.lon_lat(2.0, 0.0);
    assert!((lon - 180.0).abs() < 1e-9, "half the world's width east of the origin: {lon}");
    // EPSG:3031: the pixel at 1000 km east and 2000 km north of the pole is where the map's own inverse puts it.
    let south = Spec { keys: vec![(1024, 1), (3072, 3031)], scale: Some([100_000.0, 100_000.0, 0.0]), tiepoint: Some([0.0, 0.0, 0.0, 1_000_000.0, 2_000_000.0, 0.0]), ..rgb_spec() };
    let r = read("s", &make(&south)).unwrap();
    assert_eq!(r.crs, Crs::Metres(Projection::Antarctic));
    let want = Projection::Antarctic.lon_lat_of_metres([1_000_000.0, 2_000_000.0]);
    assert_eq!(r.lon_lat(0.0, 0.0), want);
    assert!(want[1] < -60.0, "{want:?}");
    // And back through the map's own forward projection, which is how it's drawn.
    let back = Projection::Antarctic.metres(want[0], want[1]);
    assert!((back[0] - 1_000_000.0).abs() < 0.01 && (back[1] - 2_000_000.0).abs() < 0.01);
}

#[test]
fn a_picture_with_no_known_system_or_no_place_is_refused_with_a_reason() {
    let odd = Spec { keys: vec![(1024, 1), (3072, 27700)], ..rgb_spec() };
    assert!(read("x", &make(&odd)).unwrap_err().contains("27700"));
    let lost = Spec { scale: None, tiepoint: None, ..rgb_spec() };
    assert!(!is_georeferenced(&make(&lost)), "no tags that place it");
    assert!(read("x", &make(&lost)).is_err());
    assert!(!is_georeferenced(b"not a tiff"));
    assert!(read("x", b"not a tiff").is_err());
}

#[test]
fn a_height_grid_of_floats_is_stretched_to_grey_and_nodata_is_clear() {
    let values: [f32; 8] = [0.0, 10.0, 20.0, 30.0, -9999.0, 5.0, 15.0, 25.0];
    let pixels: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    let s = Spec { samples: 1, bits: 32, format: 3, photometric: 1, pixels, nodata: Some("-9999"), ..spec() };
    let r = read("dem", &make(&s)).unwrap();
    assert_eq!(pixel(&r, 0, 0)[0], 0);
    assert_eq!(pixel(&r, 3, 0)[0], 255);
    assert_eq!(pixel(&r, 0, 1)[3], 0, "no data is see-through");
    assert_eq!(pixel(&r, 1, 0)[3], 255);
}

#[test]
fn a_picture_is_placed_by_its_corner_when_its_values_are_points() {
    // PixelIsPoint (raster type 2): the tiepoint is the middle of the first pixel.
    let s = Spec { keys: vec![(1024, 2), (1025, 2), (2048, 4326)], ..rgb_spec() };
    let r = read("pt", &make(&s)).unwrap();
    assert_eq!(r.lon_lat(0.0, 0.0), [9.75, 50.25]);
}

#[test]
fn a_tiff_without_a_place_still_goes_to_the_photo_reader_and_a_geotiff_to_the_map() {
    let placed = make(&rgb_spec());
    assert_eq!(crate::geo_formats::sniff("a.tif", &placed), Some(crate::geo_formats::Format::GeoTiff));
    let lost = make(&Spec { scale: None, tiepoint: None, keys: vec![], ..rgb_spec() });
    assert_eq!(crate::geo_formats::sniff("a.tif", &lost), Some(crate::geo_formats::Format::Photos));
    let got = crate::geo_formats::import_files(vec![("area.tif".into(), placed)], &Default::default()).unwrap();
    assert!(got.feats.is_empty());
    assert_eq!(got.rasters.len(), 1);
    assert_eq!(got.rasters[0].name, "area");
}

#[test]
fn a_big_picture_is_thinned_and_keeps_its_place() {
    let (w, h) = (5000u32, 20u32);
    let s = Spec { width: w, height: h, samples: 1, photometric: 1, pixels: vec![200; (w * h) as usize], scale: Some([0.001, 0.001, 0.0]), tiepoint: Some([0.0, 0.0, 0.0, 0.0, 10.0, 0.0]), ..spec() };
    let r = read("wide", &make(&s)).unwrap();
    assert!(r.width <= 4096 && r.width >= 2000, "{}", r.width);
    let [lon, lat] = r.lon_lat(r.width as f64, r.height as f64);
    assert!((lon - 5.0).abs() < 0.002 && (lat - 9.98).abs() < 0.002, "{lon} {lat}");
}
