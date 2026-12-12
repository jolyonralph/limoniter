use super::*;
use crate::image_meta::{AiKind, Payloads, Section, Table, Tags};

// ---- builders ----

struct E {
    tag: u16,
    typ: u16,
    count: u32,
    data: Vec<u8>,
}

fn w16(le: bool, v: u16) -> [u8; 2] {
    if le { v.to_le_bytes() } else { v.to_be_bytes() }
}
fn w32(le: bool, v: u32) -> [u8; 4] {
    if le { v.to_le_bytes() } else { v.to_be_bytes() }
}
fn short(le: bool, tag: u16, v: &[u16]) -> E {
    E { tag, typ: 3, count: v.len() as u32, data: v.iter().flat_map(|x| w16(le, *x)).collect() }
}
fn long(le: bool, tag: u16, v: &[u32]) -> E {
    E { tag, typ: 4, count: v.len() as u32, data: v.iter().flat_map(|x| w32(le, *x)).collect() }
}
fn ascii(tag: u16, s: &str) -> E {
    let mut d = s.as_bytes().to_vec();
    d.push(0);
    E { tag, typ: 2, count: d.len() as u32, data: d }
}
fn rat(le: bool, tag: u16, v: &[(u32, u32)]) -> E {
    E { tag, typ: 5, count: v.len() as u32, data: v.iter().flat_map(|(n, d)| [w32(le, *n), w32(le, *d)].concat()).collect() }
}
fn undef(tag: u16, d: Vec<u8>) -> E {
    E { tag, typ: 7, count: d.len() as u32, data: d }
}
fn byte(tag: u16, d: &[u8]) -> E {
    E { tag, typ: 1, count: d.len() as u32, data: d.to_vec() }
}

/// An IFD at absolute offset `at` (value offsets are `base` + position); returns its bytes and where each entry's
/// out-of-line value starts (relative to `base`).
fn ifd_at(le: bool, es: &[E], at: u32, base: u32, next: u32) -> (Vec<u8>, Vec<u32>) {
    let hdr = 2 + 12 * es.len() + 4;
    let mut out = w16(le, es.len() as u16).to_vec();
    let mut extra: Vec<u8> = Vec::new();
    let mut offs = Vec::new();
    for e in es {
        out.extend(w16(le, e.tag));
        out.extend(w16(le, e.typ));
        out.extend(w32(le, e.count));
        if e.data.len() <= 4 {
            let mut v = e.data.clone();
            v.resize(4, 0);
            out.extend(v);
            offs.push(0);
        } else {
            let o = at + hdr as u32 + extra.len() as u32 - base;
            offs.push(o);
            out.extend(w32(le, o));
            extra.extend(&e.data);
            if extra.len() % 2 == 1 {
                extra.push(0);
            }
        }
    }
    out.extend(w32(le, next));
    out.extend(extra);
    (out, offs)
}
fn ifd(le: bool, es: &[E], at: u32, next: u32) -> Vec<u8> {
    ifd_at(le, es, at, 0, next).0
}
fn header(le: bool, first: u32) -> Vec<u8> {
    let mut v = if le { b"II".to_vec() } else { b"MM".to_vec() };
    v.extend(w16(le, 42));
    v.extend(w32(le, first));
    v
}

fn payload_exif(d: Vec<u8>) -> Payloads {
    Payloads { exif: vec![d], ..Default::default() }
}

fn sec<'a>(t: &'a Tags, title: &str) -> &'a Section {
    t.sections.iter().find(|s| s.title.contains(title)).unwrap_or_else(|| panic!("no section {title}: have {:?}", t.sections.iter().map(|s| &s.title).collect::<Vec<_>>()))
}
fn tab<'a>(s: &'a Section, title: &str) -> &'a Table {
    s.tables.iter().find(|t| t.title.contains(title)).unwrap_or_else(|| panic!("no table {title}: have {:?}", s.tables.iter().map(|t| &t.title).collect::<Vec<_>>()))
}
fn row<'a>(t: &'a Table, key: &str) -> &'a Vec<String> {
    t.rows.iter().find(|r| r[0] == key || r[1] == key).unwrap_or_else(|| panic!("no row {key} in {}: {:?}", t.title, t.rows.iter().map(|r| r[..2].to_vec()).collect::<Vec<_>>()))
}
fn has_row(s: &Section, key: &str) -> Option<String> {
    s.rows.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
}

const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0xFF, 0xD9];

/// IFD0, Exif, GPS, Interop and IFD1 with a thumbnail, in either byte order.
fn full_exif(le: bool) -> Vec<u8> {
    let exif_es = |le: bool, interop_at: u32| {
        vec![
            rat(le, 0x829A, &[(1, 250)]),
            rat(le, 0x829D, &[(28, 10)]),
            short(le, 0x8822, &[3]),
            short(le, 0x8827, &[200]),
            undef(0x9000, b"0232".to_vec()),
            ascii(0x9003, "2023:05:14 12:30:45"),
            ascii(0x9010, "+02:00"),
            ascii(0x9011, "+02:00"),
            ascii(0x9291, "123"),
            undef(0x9101, vec![1, 2, 3, 0]),
            short(le, 0x9207, &[5]),
            short(le, 0x9208, &[21]),
            short(le, 0x9209, &[0x19]),
            rat(le, 0x920A, &[(35, 1)]),
            undef(0x9286, [b"ASCII\0\0\0".as_slice(), b"nice day"].concat()),
            undef(0xA000, b"0100".to_vec()),
            short(le, 0xA001, &[1]),
            long(le, 0xA005, &[interop_at]),
            short(le, 0xA403, &[0]),
            short(le, 0xA405, &[52]),
            short(le, 0xA406, &[2]),
            undef(0xA301, vec![1]),
            ascii(0xA434, "EF50mm f/1.8"),
            rat(le, 0xA432, &[(50, 1), (50, 1), (18, 10), (18, 10)]),
            ascii(0xBEEF, "mystery"),
        ]
    };
    let gps = |le: bool| {
        vec![
            byte(0, &[2, 3, 0, 0]),
            ascii(1, "N"),
            rat(le, 2, &[(46, 1), (30, 1), (1200, 100)]),
            ascii(3, "W"),
            rat(le, 4, &[(7, 1), (15, 1), (0, 1)]),
            byte(5, &[1]),
            rat(le, 6, &[(1234, 10)]),
            rat(le, 7, &[(12, 1), (30, 1), (45, 1)]),
            ascii(0x1D, "2023:05:14"),
        ]
    };
    let interop = |_le: bool| vec![ascii(1, "R98")];
    // Sizes don't depend on the offsets, so lay out once with zeros to find where things go.
    let sized = |a: u32, b: u32, c: u32, d: u32| {
        let ifd0 = vec![
            ascii(0x10F, "Acme"),
            ascii(0x110, "Acme Snapper 9"),
            short(le, 0x112, &[6]),
            rat(le, 0x11A, &[(72, 1)]),
            short(le, 0x128, &[2]),
            ascii(0x131, "Adobe Photoshop 25.0"),
            ascii(0x132, "2023:05:15 08:00:00"),
            long(le, 0x8769, &[a]),
            long(le, 0x8825, &[b]),
        ];
        let i0 = ifd(le, &ifd0, 8, d);
        let ex = ifd(le, &exif_es(le, c), a, 0);
        let g = ifd(le, &gps(le), b, 0);
        let it = ifd(le, &interop(le), c, 0);
        (i0, ex, g, it)
    };
    let (i0, ex, g, it) = sized(0, 0, 0, 0);
    let a = 8 + i0.len() as u32;
    let b = a + ex.len() as u32;
    let c = b + g.len() as u32;
    let d = c + it.len() as u32;
    let (i0, ex, g, it) = sized(a, b, c, d);
    let ifd1_probe = ifd(le, &[short(le, 0x103, &[6]), long(le, 0x201, &[0]), long(le, 0x202, &[JPEG.len() as u32])], d, 0);
    let thumb_at = d + ifd1_probe.len() as u32;
    let ifd1 = ifd(le, &[short(le, 0x103, &[6]), long(le, 0x201, &[thumb_at]), long(le, 0x202, &[JPEG.len() as u32])], d, 0);
    let mut all = header(le, 8);
    for p in [i0, ex, g, it, ifd1, JPEG.to_vec()] {
        all.extend(p);
    }
    all
}

fn check_full(le: bool) {
    let t = read(&payload_exif(full_exif(le)));
    let s = sec(&t, "EXIF / TIFF");
    assert!(has_row(s, "Byte order").unwrap().contains(if le { "Little" } else { "Big" }));
    let i0 = tab(s, "IFD0");
    assert_eq!(row(i0, "Make")[4], "Acme");
    assert_eq!(row(i0, "Orientation")[4], "Rotate 90 CW");
    assert_eq!(row(i0, "Orientation")[0], "0x0112");
    assert_eq!(row(i0, "ResolutionUnit")[4], "inches");
    assert_eq!(row(i0, "XResolution")[5], "72/1");
    assert_eq!(row(i0, "XResolution")[2], "RATIONAL");
    // DateTime has no offset or subsec of its own.
    assert_eq!(row(i0, "DateTime")[4], "2023-05-15 08:00:00 +02:00");
    let ex = tab(s, "Exif IFD");
    assert_eq!(row(ex, "ExposureTime")[4], "1/250 s");
    assert_eq!(row(ex, "FNumber")[4], "f/2.8");
    assert_eq!(row(ex, "ExposureProgram")[4], "Aperture-priority AE");
    assert_eq!(row(ex, "ExifVersion")[4], "2.32");
    assert_eq!(row(ex, "DateTimeOriginal")[4], "2023-05-14 12:30:45.123 +02:00");
    assert_eq!(row(ex, "ComponentsConfiguration")[4], "Y Cb Cr -");
    assert_eq!(row(ex, "MeteringMode")[4], "Multi-segment");
    assert_eq!(row(ex, "LightSource")[4], "D65");
    assert_eq!(row(ex, "Flash")[4], "Flash fired, auto mode");
    assert_eq!(row(ex, "FocalLength")[4], "35 mm");
    assert_eq!(row(ex, "UserComment")[4], "[ASCII] nice day");
    assert_eq!(row(ex, "FlashpixVersion")[4], "1.00");
    assert_eq!(row(ex, "ColorSpace")[4], "sRGB");
    assert_eq!(row(ex, "WhiteBalance")[4], "Auto");
    assert_eq!(row(ex, "SceneCaptureType")[4], "Portrait");
    assert_eq!(row(ex, "SceneType")[4], "Directly photographed");
    assert!(row(ex, "LensSpecification")[4].contains("50 mm"));
    assert_eq!(row(ex, "0xBEEF")[1], "Unknown");
    assert_eq!(row(ex, "0xBEEF")[5], "\"mystery\"");
    let io = tab(s, "Interoperability");
    assert_eq!(row(io, "InteroperabilityIndex")[4], "R98");
    let g = tab(s, "GPS IFD");
    assert_eq!(row(g, "GPSVersionID")[4], "2.3.0.0");
    assert_eq!(row(g, "GPSLatitude")[4], "46° 30′ 12.00″ N");
    assert_eq!(row(g, "GPSLongitudeRef")[4], "West");
    assert_eq!(row(g, "GPSAltitude")[4], "123.4 m below sea level");
    assert_eq!(row(g, "GPSTimeStamp")[4], "12:30:45.00 UTC");
    assert_eq!(row(g, "GPSDateStamp")[4], "2023-05-14");
    let (lat, lon, alt) = t.location.unwrap();
    assert!((lat - 46.503333).abs() < 1e-5, "{lat}");
    assert!((lon + 7.25).abs() < 1e-9, "{lon}");
    assert_eq!(alt, Some(-123.4));
    assert_eq!(t.orientation, Some(6));
    assert!(s.tables.iter().any(|t| t.title.contains("IFD1")));
    assert_eq!(t.embedded.len(), 1);
    assert_eq!(t.embedded[0].1, JPEG);
    assert!(t.embedded[0].0.contains("thumbnail"));
    let gps = sec(&t, "GPS");
    assert_eq!(has_row(gps, "Latitude").unwrap(), "46.503333°");
    // Summary.
    let sum: std::collections::HashMap<_, _> = t.summary.iter().cloned().collect();
    assert_eq!(sum["Camera"], "Acme Snapper 9");
    assert_eq!(sum["Taken"], "2023-05-14 12:30:45.123 +02:00");
    assert_eq!(sum["Exposure"], "1/250 s, f/2.8, ISO 200, 35 mm (52 mm equivalent)");
    assert_eq!(sum["Software"], "Adobe Photoshop 25.0");
    assert!(sum["Lens"].contains("EF50mm"));
    assert!(t.ai.is_none(), "{:?}", t.ai);
}

#[test]
fn exif_little_endian_every_ifd() {
    check_full(true);
}

#[test]
fn exif_big_endian_every_ifd() {
    check_full(false);
}

#[test]
fn exif_bad_offsets_are_reported_and_the_rest_read() {
    let le = true;
    let es = vec![ascii(0x10F, "Acme"), E { tag: 0x110, typ: 2, count: 40, data: vec![] }, short(le, 0x112, &[3])];
    let mut b = ifd(le, &es, 8, 0);
    // Make the second entry's value offset point far outside.
    b[2 + 12 + 8..2 + 12 + 12].copy_from_slice(&w32(le, 99999));
    // ... and the first IFD's next pointer outside too.
    let n = b.len();
    let mut data = header(le, 8);
    data.extend(&b);
    let at = 8 + 2 + 36;
    data[at..at + 4].copy_from_slice(&w32(le, 5000));
    let _ = n;
    let t = read(&payload_exif(data));
    let s = sec(&t, "EXIF / TIFF");
    let i0 = tab(s, "IFD0");
    assert_eq!(row(i0, "Make")[4], "Acme");
    assert!(row(i0, "Model")[4].contains("outside the data"), "{:?}", row(i0, "Model"));
    assert_eq!(row(i0, "Orientation")[4], "Rotate 180");
    assert!(s.rows.iter().any(|(k, v)| k == "Problem" && v.contains("outside the data")));
    assert!(s.rows.iter().any(|(k, v)| k == "Note" && v.contains("next IFD")));
}

#[test]
fn exif_loops_and_junk_are_survivable() {
    let le = true;
    // IFD0 whose next pointer points back at itself.
    let mut data = header(le, 8);
    data.extend(ifd(le, &[ascii(0x10F, "Loop")], 8, 8));
    let t = read(&payload_exif(data));
    assert_eq!(row(tab(sec(&t, "EXIF"), "IFD0"), "Make")[4], "Loop");
    // Not TIFF at all.
    let t = read(&payload_exif(b"garbage that is long enough".to_vec()));
    assert!(has_row(sec(&t, "EXIF"), "Problem").is_some());
    // Cut short in the middle of the entries.
    let mut data = header(true, 8);
    data.extend(ifd(true, &[ascii(0x10F, "Cut"), short(true, 0x112, &[1]), short(true, 0x128, &[2])], 8, 0));
    data.truncate(8 + 2 + 12 + 5);
    let t = read(&payload_exif(data));
    assert!(!sec(&t, "EXIF").tables[0].rows.is_empty());
}

#[test]
fn exif_signed_float_and_long_types() {
    let le = true;
    let es = vec![
        E { tag: 0x9204, typ: 10, count: 1, data: [w32(le, (-7i32) as u32), w32(le, 10)].concat() },
        E { tag: 0x9203, typ: 11, count: 1, data: 1.5f32.to_le_bytes().to_vec() },
        E { tag: 0xA500, typ: 12, count: 1, data: 2.2f64.to_le_bytes().to_vec() },
        E { tag: 0x9201, typ: 10, count: 1, data: [w32(le, 8), w32(le, 1)].concat() },
        E { tag: 0x4747, typ: 9, count: 1, data: w32(le, (-5i32) as u32).to_vec() },
        E { tag: 0x0100, typ: 16, count: 1, data: 4000u64.to_le_bytes().to_vec() },
        E { tag: 0x0101, typ: 99, count: 1, data: vec![0; 4] },
    ];
    let mut data = header(le, 8);
    data.extend(ifd(le, &es, 8, 0));
    let t = read(&payload_exif(data));
    let i = &sec(&t, "EXIF").tables[0];
    assert_eq!(row(i, "ExposureBiasValue")[4], "-0.7 EV");
    assert_eq!(row(i, "BrightnessValue")[4], "1.5 EV");
    assert_eq!(row(i, "Gamma")[4], "2.2");
    assert_eq!(row(i, "ShutterSpeedValue")[4], "1/256 s");
    assert_eq!(row(i, "ImageWidth")[4], "4000");
    assert!(row(i, "ImageLength")[4].contains("unknown type"));
}

#[test]
fn exif_sub_ifds_and_tiff_ifd_chain() {
    let le = true;
    // IFD0 -> SubIFDs (two), -> IFD1 -> IFD2.
    let probe = |a: u32, b: u32, n: u32| ifd(le, &[long(le, 0x14A, &[a, b]), short(le, 0x100, &[1])], 8, n);
    let l0 = probe(0, 0, 0).len() as u32;
    let sub = |v: u16| ifd(le, &[short(le, 0x100, &[v])], 0, 0);
    let ls = sub(1).len() as u32;
    let (a, b) = (8 + l0, 8 + l0 + ls);
    let n1 = b + ls;
    let i1 = |at: u32, next: u32| ifd(le, &[short(le, 0x100, &[77])], at, next);
    let n2 = n1 + i1(0, 0).len() as u32;
    let mut data = header(le, 8);
    data.extend(probe(a, b, n1));
    data.extend(ifd(le, &[short(le, 0x100, &[11])], a, 0));
    data.extend(ifd(le, &[short(le, 0x100, &[22])], b, 0));
    data.extend(i1(n1, n2));
    data.extend(ifd(le, &[short(le, 0x100, &[99])], n2, 0));
    let mut p = payload_exif(data);
    p.tiff_file = true;
    let t = read(&p);
    let s = sec(&t, "EXIF / TIFF");
    for title in ["IFD0", "SubIFD 1", "SubIFD 2", "IFD1 (next image)", "IFD2"] {
        assert!(s.tables.iter().any(|t| t.title.contains(title)), "missing {title}");
    }
    assert_eq!(row(tab(s, "SubIFD 2"), "ImageWidth")[4], "22");
    assert_eq!(row(tab(s, "IFD2"), "ImageWidth")[4], "99");
}

// ---- maker notes ----

/// A TIFF whose Exif IFD holds a maker note made by `mn(position of the note)`.
fn with_maker(le: bool, make: &str, mn: impl Fn(u32) -> Vec<u8>) -> Vec<u8> {
    let build = |note: Vec<u8>, a: u32| {
        let i0 = vec![ascii(0x10F, make), long(le, 0x8769, &[a])];
        let ex = vec![undef(0x927C, note)];
        (i0, ex)
    };
    let (i0, ex) = build(vec![0; 8], 0);
    let l0 = ifd(le, &i0, 8, 0).len() as u32;
    let a = 8 + l0;
    let dummy_len = mn(0).len();
    let (_, ex_off) = ifd_at(le, &build(vec![0; dummy_len], a).1, a, 0, 0);
    let _ = ex;
    let mn_abs = ex_off[0];
    let note = mn(mn_abs);
    let (i0, ex) = build(note, a);
    let mut data = header(le, 8);
    data.extend(ifd(le, &i0, 8, 0));
    data.extend(ifd(le, &ex, a, 0));
    data
}

fn maker_table<'a>(t: &'a Tags, maker: &str) -> (&'a Section, &'a Table) {
    let s = sec(t, &format!("Maker notes: {maker}"));
    (s, &s.tables[0])
}

#[test]
fn maker_canon_big_endian_headerless() {
    let le = false;
    let data = with_maker(le, "Canon", |_| ifd(le, &[ascii(0x9, "Bob"), long(le, 0x10, &[0x80000174]), long(le, 0x77, &[5])], 0, 0));
    let t = read(&payload_exif(data));
    let (s, m) = maker_table(&t, "Canon");
    assert_eq!(row(m, "OwnerName")[4], "Bob");
    assert_eq!(row(m, "CanonModelID")[4], "2147484020");
    assert_eq!(row(m, "0x0077")[1], "Unknown");
    assert!(has_row(s, "Tag names").unwrap().contains("named"));
}

#[test]
fn maker_canon_camera_settings_array_named() {
    let le = true;
    // Offsets count from the TIFF start; the note's IFD is at the note; the array sits after it.
    let data = with_maker(le, "Canon", |abs| {
        let probe = ifd(le, &[short(le, 0x1, &[0; 4])], abs, 0);
        let _ = probe;
        let vals: Vec<u16> = vec![8, 1, 2, 3];
        ifd(le, &[short(le, 0x1, &vals)], abs, 0)
    });
    let t = read(&payload_exif(data));
    let s = sec(&t, "Maker notes: Canon");
    let arr = tab(s, "Canon camera settings");
    assert_eq!(arr.rows[1][1], "MacroMode");
    assert_eq!(arr.rows[3][2], "3 (Fine)");
    assert_eq!(arr.rows[1][2], "1 (Macro)");
    assert_eq!(arr.rows[3][1], "Quality");
}

#[test]
fn maker_nikon_type3_own_header() {
    let le = false;
    let data = with_maker(le, "NIKON CORPORATION", |_| {
        let mut n = b"Nikon\0\x02\x10\0\0".to_vec();
        n.extend(header(false, 8));
        n.extend(ifd(false, &[undef(0x1, b"0210".to_vec()), short(false, 0x2, &[100, 100]), short(false, 0x83, &[1])], 8, 0));
        n
    });
    let t = read(&payload_exif(data));
    let (s, m) = maker_table(&t, "Nikon");
    assert!(has_row(s, "Format").unwrap().contains("type 3"));
    assert_eq!(row(m, "MakerNoteVersion")[4], "2.10");
    assert_eq!(row(m, "ISO")[4], "100, 100");
    assert_eq!(row(m, "LensType")[0], "0x0083");
}

#[test]
fn maker_nikon_type1_and_sony_and_panasonic_and_pentax() {
    let le = true;
    let t = read(&payload_exif(with_maker(le, "NIKON", |abs| {
        let mut n = b"Nikon\0\x01\0".to_vec();
        n.extend(ifd(le, &[short(le, 0x3, &[1]), short(le, 0x4, &[2])], abs + 8, 0));
        n
    })));
    let (s, m) = maker_table(&t, "Nikon");
    assert!(has_row(s, "Format").unwrap().contains("type 1"));
    assert_eq!(row(m, "ColorMode")[1], "ColorMode");
    assert_eq!(row(m, "Quality")[4], "2");

    let t = read(&payload_exif(with_maker(le, "SONY", |abs| {
        let mut n = b"SONY DSC \0\0\0".to_vec();
        n.extend(ifd(le, &[long(le, 0x102, &[1]), long(le, 0xB001, &[0x102])], abs + 12, 0));
        n
    })));
    let (_, m) = maker_table(&t, "Sony");
    assert_eq!(row(m, "Quality")[4], "1");
    assert_eq!(row(m, "SonyModelID")[4], "258");

    let t = read(&payload_exif(with_maker(le, "Panasonic", |abs| {
        let mut n = b"Panasonic\0\0\0".to_vec();
        n.extend(ifd(le, &[short(le, 0x1, &[2]), short(le, 0x1F, &[6])], abs + 12, 0));
        n
    })));
    let (_, m) = maker_table(&t, "Panasonic");
    assert_eq!(row(m, "ImageQuality")[4], "2");
    assert_eq!(row(m, "ShootingMode")[4], "6");

    let t = read(&payload_exif(with_maker(false, "PENTAX Corporation", |abs| {
        let mut n = b"AOC\0MM".to_vec();
        n.extend(ifd(false, &[short(false, 0x8, &[3]), short(false, 0x1A, &[1])], abs + 6, 0));
        n
    })));
    let (s, m) = maker_table(&t, "Pentax");
    assert!(has_row(s, "Format").unwrap().contains("AOC"));
    assert_eq!(row(m, "Quality")[4], "3");
    assert_eq!(row(m, "WhiteBalance")[4], "1");
}

#[test]
fn maker_fujifilm_little_endian_own_base() {
    // The TIFF is big-endian; the note is little-endian with offsets from its own start.
    let data = with_maker(false, "FUJIFILM", |_| {
        let mut n = b"FUJIFILM".to_vec();
        n.extend(12u32.to_le_bytes());
        // Entries: Quality "FINE" (out of line: offset 12 + ifd size), Sharpness.
        let probe = ifd(true, &[ascii(0x1000, "FINE"), short(true, 0x1001, &[3])], 12, 0);
        let (mut b, _) = ifd_at(true, &[ascii(0x1000, "FINE"), short(true, 0x1001, &[3])], 12, 0, 0);
        let _ = probe;
        n.append(&mut b);
        n
    });
    let t = read(&payload_exif(data));
    let (s, m) = maker_table(&t, "Fujifilm");
    assert_eq!(row(m, "Quality")[4], "FINE");
    assert_eq!(row(m, "Sharpness")[4], "3");
    assert!(has_row(s, "Format").unwrap().contains("little-endian"));
}

#[test]
fn maker_olympus_with_equipment_sub_ifd() {
    let le = true;
    let data = with_maker(le, "OLYMPUS IMAGING CORP.", |_| {
        let mut n = b"OLYMPUS\0II\x03\0".to_vec();
        let main_len = ifd(le, &[short(le, 0x201, &[1]), long(le, 0x2010, &[0])], 12, 0).len() as u32;
        // Offsets count from the note's start: the main IFD is at 12.
        n.extend(ifd_at(le, &[short(le, 0x201, &[1]), long(le, 0x2010, &[12 + main_len])], 12, 0, 0).0);
        n.extend(ifd_at(le, &[ascii(0x203, "M.Zuiko 12-40"), short(le, 0x201, &[7])], 12 + main_len, 0, 0).0);
        n
    });
    let t = read(&payload_exif(data));
    let s = sec(&t, "Maker notes: Olympus");
    assert_eq!(row(&s.tables[0], "Quality")[4], "1");
    let eq = tab(s, "Olympus equipment");
    assert_eq!(row(eq, "LensModel")[4], "M.Zuiko 12-40");
    assert_eq!(row(eq, "LensType")[0], "0x0201");
}

#[test]
fn maker_apple_big_endian_inside_little() {
    let data = with_maker(true, "Apple", |_| {
        let mut n = b"Apple iOS\0\0\x01MM".to_vec();
        n.extend(ifd_at(false, &[long(false, 0x1, &[14]), long(false, 0xA, &[3]), ascii(0x11, "ABCDEFGH-1234")], 14, 0, 0).0);
        n
    });
    // Offsets here count from the note, so the out-of-line string needs base = note start: build by hand instead.
    let _ = data;
    let le = true;
    let data = with_maker(le, "Apple", |_| {
        let mut n = b"Apple iOS\0\0\x01MM".to_vec();
        n.extend(ifd(false, &[long(false, 0x1, &[14]), long(false, 0xA, &[3])], 14, 0));
        n
    });
    let t = read(&payload_exif(data));
    let (s, m) = maker_table(&t, "Apple");
    assert_eq!(row(m, "MakerNoteVersion")[4], "14");
    assert_eq!(row(m, "HDRImageType")[4], "3");
    assert!(has_row(s, "Format").unwrap().contains("Apple"));
}

#[test]
fn maker_samsung_and_unknown_maker() {
    let le = true;
    let t = read(&payload_exif(with_maker(le, "SAMSUNG", |abs| {
        let _ = abs;
        ifd(le, &[undef(0x1, b"0100".to_vec()), long(le, 0xA003, &[9])], abs, 0)
    })));
    let (_, m) = maker_table(&t, "Samsung");
    assert_eq!(row(m, "LensType")[4], "9");
    // A maker with no table: read by structure, shown by number.
    let t = read(&payload_exif(with_maker(le, "Leica Camera AG", |abs| ifd(le, &[short(le, 0x4, &[1]), short(le, 0x5, &[2])], abs, 0))));
    let (s, m) = maker_table(&t, "Leica");
    assert_eq!(row(m, "0x0004")[1], "Unknown");
    assert_eq!(row(m, "0x0005")[4], "2");
    assert!(has_row(s, "Tag names").unwrap().contains("not named"));
    // Junk that isn't an IFD at all.
    let t = read(&payload_exif(with_maker(le, "Mystery", |_| vec![0xAB; 40])));
    let s = sec(&t, "Maker notes");
    assert!(s.rows.iter().any(|(_, v)| v.contains("isn't recognised")));
}

// ---- IPTC ----

fn dataset(rec: u8, ds: u8, v: &[u8]) -> Vec<u8> {
    let mut o = vec![0x1C, rec, ds];
    o.extend((v.len() as u16).to_be_bytes());
    o.extend(v);
    o
}

fn iptc_block() -> Vec<u8> {
    let mut b = Vec::new();
    b.extend(dataset(1, 90, &[0x1B, 0x25, 0x47]));
    b.extend(dataset(2, 0, &[0, 4]));
    b.extend(dataset(2, 5, "Café au lait".as_bytes()));
    b.extend(dataset(2, 25, b"coffee"));
    b.extend(dataset(2, 25, b"milk"));
    b.extend(dataset(2, 55, b"20230514"));
    b.extend(dataset(2, 60, b"123045+0200"));
    b.extend(dataset(2, 80, "Zoë".as_bytes()));
    b.extend(dataset(2, 116, b"(c) 2023 Zoe"));
    b.extend(dataset(2, 120, b"A cup."));
    b.extend(dataset(2, 202, &[1, 2, 3]));
    // Extended length: 0x8002 then a 2-byte length.
    let mut ext = vec![0x1C, 2, 105, 0x80, 0x02, 0x00, 0x05];
    ext.extend(b"Hello");
    b.extend(ext);
    b
}

#[test]
fn iptc_every_dataset_named_repeats_kept() {
    let t = read(&Payloads { iptc: vec![iptc_block()], ..Default::default() });
    let s = sec(&t, "IPTC-IIM");
    let tb = &s.tables[0];
    assert_eq!(row(tb, "ObjectName")[3], "Café au lait");
    assert_eq!(tb.rows.iter().filter(|r| r[1] == "Keywords").count(), 2);
    assert_eq!(row(tb, "2:25")[3], "coffee");
    assert_eq!(row(tb, "CodedCharacterSet")[3], "UTF-8 (ESC % G)");
    assert_eq!(row(tb, "RecordVersion")[3], "4");
    assert_eq!(row(tb, "DateCreated")[3], "2023-05-14");
    assert_eq!(row(tb, "TimeCreated")[3], "12:30:45 +0200");
    assert_eq!(row(tb, "Headline")[3], "Hello");
    assert!(row(tb, "ObjectPreviewData")[3].contains("3 bytes"));
    assert_eq!(has_row(s, "Character set").unwrap(), "UTF-8");
    let sum: std::collections::HashMap<_, _> = t.summary.iter().cloned().collect();
    assert_eq!(sum["Author"], "Zoë");
    assert_eq!(sum["Copyright"], "(c) 2023 Zoe");
}

#[test]
fn iptc_latin1_without_charset_and_damage() {
    let mut b = dataset(2, 90, &[b'M', 0xFC, b'n', b'c', b'h', b'e', b'n']);
    b.extend(dataset(2, 5, &[0x4D, 0xE9]));
    b.extend([0x1C, 2, 120, 0x00, 0xFF, b'x']);
    let t = read(&Payloads { iptc: vec![b], ..Default::default() });
    let s = sec(&t, "IPTC");
    assert_eq!(row(&s.tables[0], "City")[3], "München");
    assert_eq!(row(&s.tables[0], "ObjectName")[3], "Mé");
    assert!(s.rows.iter().any(|(k, v)| k == "Problem" && v.contains("runs past the end")));
}

// ---- XMP ----

const XMP: &str = r#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
<rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:xmp="http://ns.adobe.com/xap/1.0/"
 xmlns:tiff="http://ns.adobe.com/tiff/1.0/" xmlns:Iptc4xmpCore="http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/"
 xmlns:xmpMM="http://ns.adobe.com/xap/1.0/mm/" xmlns:stEvt="http://ns.adobe.com/xap/1.0/sType/ResourceEvent#"
 xmlns:exif="http://ns.adobe.com/exif/1.0/" tiff:Make="Acme" tiff:Orientation="3" exif:GPSLatitude="46,30.5N" exif:GPSLongitude="7,15W">
 <dc:creator><rdf:Seq><rdf:li>Ann</rdf:li><rdf:li>Bob</rdf:li></rdf:Seq></dc:creator>
 <dc:title><rdf:Alt><rdf:li xml:lang="x-default">Hello</rdf:li><rdf:li xml:lang="fr">Bonjour</rdf:li></rdf:Alt></dc:title>
 <dc:subject><rdf:Bag><rdf:li>a</rdf:li><rdf:li>b</rdf:li></rdf:Bag></dc:subject>
 <Iptc4xmpCore:CreatorContactInfo rdf:parseType="Resource"><Iptc4xmpCore:CiEmailWork>a@b.c</Iptc4xmpCore:CiEmailWork></Iptc4xmpCore:CreatorContactInfo>
 <xmp:CreatorTool>Acme Edit 2</xmp:CreatorTool>
 <xmp:Rating>4</xmp:Rating>
 <xmpMM:DerivedFrom rdf:parseType="Resource"><stEvt:when>now</stEvt:when></xmpMM:DerivedFrom>
 <xmpMM:History><rdf:Seq><rdf:li rdf:parseType="Resource"><stEvt:action>saved</stEvt:action><stEvt:softwareAgent>Adobe Photoshop 25.0 (Windows)</stEvt:softwareAgent></rdf:li></rdf:Seq></xmpMM:History>
</rdf:Description></rdf:RDF></x:xmpmeta>
<?xpacket end="w"?>"#;

#[test]
fn xmp_flattened_by_namespace() {
    let t = read(&Payloads { xmp: vec![XMP.to_string()], ..Default::default() });
    let s = sec(&t, "XMP");
    let dc = tab(s, "Dublin Core");
    assert_eq!(row(dc, "dc:creator[1]")[1], "Ann");
    assert_eq!(row(dc, "dc:creator[2]")[1], "Bob");
    assert_eq!(row(dc, "dc:creator[2]")[3], "Seq item");
    assert_eq!(row(dc, "dc:title[2]")[1], "Bonjour");
    assert_eq!(row(dc, "dc:title[2]")[2], "fr");
    assert_eq!(row(dc, "dc:title[1]")[2], "x-default");
    assert_eq!(row(dc, "dc:subject[2]")[3], "Bag item");
    let core = tab(s, "IPTC Core");
    assert_eq!(row(core, "Iptc4xmpCore:CreatorContactInfo/Iptc4xmpCore:CiEmailWork")[1], "a@b.c");
    assert_eq!(row(core, "Iptc4xmpCore:CreatorContactInfo/Iptc4xmpCore:CiEmailWork")[3], "Struct field");
    let mm = tab(s, "XMP Media Management");
    assert_eq!(row(mm, "xmpMM:History[1]/stEvt:softwareAgent")[1], "Adobe Photoshop 25.0 (Windows)");
    assert_eq!(row(mm, "xmpMM:DerivedFrom/stEvt:when")[1], "now");
    assert_eq!(row(tab(s, "TIFF"), "tiff:Make")[1], "Acme");
    assert!(s.tables.last().unwrap().title.contains("pretty-printed"));
    assert!(s.tables.last().unwrap().rows.len() > 10);
    assert!(s.tables.last().unwrap().rows.iter().any(|r| r[1].contains("<dc:creator>")));
    assert_eq!(t.orientation, Some(3));
    let (lat, lon, _) = t.location.unwrap();
    assert!((lat - 46.508333).abs() < 1e-5 && (lon + 7.25).abs() < 1e-9);
    let sum: std::collections::HashMap<_, _> = t.summary.iter().cloned().collect();
    assert_eq!(sum["Author"], "Ann");
    assert_eq!(sum["Software"], "Acme Edit 2");
    assert!(t.ai.is_none(), "Photoshop alone is not AI: {:?}", t.ai);
}

#[test]
fn xmp_broken_packet_is_shown_as_text() {
    let t = read(&Payloads { xmp: vec!["<x:xmpmeta><rdf:RDF><oops></x:xmpmeta>".to_string()], ..Default::default() });
    let s = sec(&t, "XMP");
    assert!(has_row(s, "Problem").unwrap().contains("isn't valid XML"));
}

#[test]
fn xmp_thumbnail_goes_to_embedded() {
    // base64 of the tiny JPEG.
    let b64 = "/9j/4AAQ/9k=";
    assert_eq!(base64(b64).unwrap(), JPEG);
    let x = format!(
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:xmpGImg="http://ns.adobe.com/xap/1.0/g/img/"><xmp:Thumbnails><rdf:Alt><rdf:li rdf:parseType="Resource"><xmpGImg:image>{b64}</xmpGImg:image></rdf:li></rdf:Alt></xmp:Thumbnails></rdf:Description></rdf:RDF></x:xmpmeta>"#
    );
    let t = read(&Payloads { xmp: vec![x], ..Default::default() });
    assert_eq!(t.embedded.len(), 1);
    assert_eq!(t.embedded[0].1, JPEG);
}

// ---- ICC ----

fn be(v: u32) -> [u8; 4] {
    v.to_be_bytes()
}

fn icc_profile() -> Vec<u8> {
    let mut tags: Vec<(&[u8; 4], Vec<u8>)> = Vec::new();
    let mut desc = b"desc".to_vec();
    desc.extend(be(0));
    desc.extend(be(9));
    desc.extend(b"Test sRGB\0");
    tags.push((b"desc", desc));
    let mut cprt = b"text".to_vec();
    cprt.extend(be(0));
    cprt.extend(b"No rights\0");
    tags.push((b"cprt", cprt));
    let xyz = |x: f64, y: f64, z: f64| {
        let mut v = b"XYZ ".to_vec();
        v.extend(be(0));
        for c in [x, y, z] {
            v.extend(((c * 65536.0) as i32 as u32).to_be_bytes());
        }
        v
    };
    tags.push((b"wtpt", xyz(0.9505, 1.0, 1.089)));
    tags.push((b"rXYZ", xyz(0.4361, 0.2225, 0.0139)));
    let mut curv = b"curv".to_vec();
    curv.extend(be(0));
    curv.extend(be(1));
    curv.extend([0x02, 0x33, 0, 0]);
    tags.push((b"rTRC", curv));
    let mut curv2 = b"curv".to_vec();
    curv2.extend(be(0));
    curv2.extend(be(3));
    for p in [0u16, 32768, 65535] {
        curv2.extend(p.to_be_bytes());
    }
    curv2.extend([0, 0]);
    tags.push((b"gTRC", curv2));
    let mut chad = b"sf32".to_vec();
    chad.extend(be(0));
    for v in [1.0f64, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0] {
        chad.extend(((v * 65536.0) as i32 as u32).to_be_bytes());
    }
    tags.push((b"chad", chad));
    let table_len = 4 + 12 * tags.len();
    let mut body = Vec::new();
    let mut table = be(tags.len() as u32).to_vec();
    let mut pos = 128 + table_len;
    for (sig, data) in &tags {
        table.extend(*sig);
        table.extend(be(pos as u32));
        table.extend(be(data.len() as u32));
        body.extend(data);
        pos += data.len();
    }
    let mut h = vec![0u8; 128];
    h[4..8].copy_from_slice(b"lcms");
    h[8] = 4;
    h[9] = 0x30;
    h[12..16].copy_from_slice(b"mntr");
    h[16..20].copy_from_slice(b"RGB ");
    h[20..24].copy_from_slice(b"XYZ ");
    for (i, v) in [2023u16, 5, 14, 12, 30, 45].iter().enumerate() {
        h[24 + i * 2..26 + i * 2].copy_from_slice(&v.to_be_bytes());
    }
    h[36..40].copy_from_slice(b"acsp");
    h[40..44].copy_from_slice(b"MSFT");
    h[44..48].copy_from_slice(&be(1));
    h[48..52].copy_from_slice(b"ACME");
    h[52..56].copy_from_slice(b"mod1");
    h[64..68].copy_from_slice(&be(1));
    h[68..72].copy_from_slice(&be((0.9642 * 65536.0) as u32));
    h[72..76].copy_from_slice(&be(65536));
    h[80..84].copy_from_slice(b"lcms");
    h[84..100].copy_from_slice(&[0xAB; 16]);
    let total = (128 + table.len() + body.len()) as u32;
    h[0..4].copy_from_slice(&be(total));
    [h, table, body].concat()
}

#[test]
fn icc_header_and_tags() {
    let t = read(&Payloads { icc: Some(icc_profile()), ..Default::default() });
    let s = sec(&t, "ICC profile");
    assert_eq!(has_row(s, "Description").unwrap(), "Test sRGB");
    assert_eq!(has_row(s, "Version").unwrap(), "4.3.0");
    assert!(has_row(s, "Profile class").unwrap().contains("Display device"));
    assert_eq!(has_row(s, "Colour space").unwrap(), "RGB");
    assert_eq!(has_row(s, "Profile connection space").unwrap(), "XYZ");
    assert_eq!(has_row(s, "Created").unwrap(), "2023-05-14 12:30:45");
    assert_eq!(has_row(s, "Primary platform").unwrap(), "Microsoft");
    assert_eq!(has_row(s, "Device manufacturer").unwrap(), "ACME");
    assert_eq!(has_row(s, "Rendering intent").unwrap(), "Media-relative colorimetric");
    assert!(has_row(s, "Flags").unwrap().contains("embedded"));
    assert_eq!(has_row(s, "Profile creator").unwrap(), "lcms");
    assert_eq!(has_row(s, "Profile ID").unwrap(), "ab".repeat(16));
    assert_eq!(has_row(s, "Copyright").unwrap(), "No rights");
    assert!(has_row(s, "Illuminant (PCS)").unwrap().starts_with("X 0.9642"));
    let tg = &s.tables[0];
    assert_eq!(tg.rows.len(), 7);
    assert_eq!(row(tg, "wtpt")[5], "X 0.9505, Y 1.0000, Z 1.0890");
    assert_eq!(row(tg, "wtpt")[1], "MediaWhitePoint");
    assert_eq!(row(tg, "rTRC")[5], "Gamma 2.1992");
    assert!(row(tg, "gTRC")[5].starts_with("Curve of 3 points"));
    assert_eq!(row(tg, "chad")[5], "1.0000, 0.0000, 0.0000, 0.0000, 1.0000, 0.0000, 0.0000, 0.0000, 1.0000");
}

#[test]
fn icc_damaged_is_reported() {
    let mut p = icc_profile();
    p.truncate(200);
    let t = read(&Payloads { icc: Some(p), ..Default::default() });
    assert!(sec(&t, "ICC").tables[0].rows.iter().any(|r| r[5].contains("outside the profile")));
    let t = read(&Payloads { icc: Some(vec![0; 20]), ..Default::default() });
    assert!(has_row(sec(&t, "ICC"), "Problem").is_some());
}

// ---- Photoshop ----

fn res(id: u16, name: &str, data: &[u8]) -> Vec<u8> {
    let mut v = b"8BIM".to_vec();
    v.extend(id.to_be_bytes());
    v.push(name.len() as u8);
    v.extend(name.as_bytes());
    if (1 + name.len()) % 2 == 1 {
        v.push(0);
    }
    v.extend((data.len() as u32).to_be_bytes());
    v.extend(data);
    if data.len() % 2 == 1 {
        v.push(0);
    }
    v
}

#[test]
fn photoshop_resources_read_and_pass_on() {
    let mut resolution = Vec::new();
    resolution.extend((300u32 << 16).to_be_bytes());
    resolution.extend([0, 1, 0, 1]);
    resolution.extend((300u32 << 16).to_be_bytes());
    resolution.extend([0, 1, 0, 1]);
    let mut thumb = Vec::new();
    for v in [1u32, 1, 1, 4, 8, JPEG.len() as u32] {
        thumb.extend(v.to_be_bytes());
    }
    thumb.extend([0, 24, 0, 1]);
    thumb.extend(JPEG);
    let mut block = Vec::new();
    block.extend(res(0x03ED, "", &resolution));
    block.extend(res(0x03F0, "cap", b"\x07A photo"));
    block.extend(res(0x0404, "", &iptc_block()));
    block.extend(res(0x0424, "", XMP.as_bytes()));
    block.extend(res(0x040C, "", &thumb));
    block.extend(res(0x040F, "", &icc_profile()));
    block.extend(res(0x0425, "", &[0xAB; 16]));
    block.extend(res(0x0406, "", &[0, 80, 0, 1, 0, 3]));
    block.extend(res(0x2000, "odd", &[1, 2, 3]));
    let t = read(&Payloads { photoshop: vec![block], ..Default::default() });
    let s = sec(&t, "Photoshop image resources");
    let tb = &s.tables[0];
    assert_eq!(tb.rows.len(), 9);
    assert_eq!(row(tb, "ResolutionInfo")[4], "300 x 300 pixels per inch");
    assert_eq!(row(tb, "Caption")[4], "A photo");
    assert_eq!(row(tb, "0x0425")[4], "ab".repeat(16));
    assert!(row(tb, "JPEG quality")[4].contains("Quality 80"));
    assert_eq!(row(tb, "0x2000")[2], "odd");
    assert_eq!(row(tb, "0x2000")[1], "Unknown");
    // IPTC, XMP and ICC found inside were read in their own sections, labelled.
    assert!(t.sections.iter().any(|s| s.title.contains("IPTC-IIM") && s.title.contains("Photoshop")));
    assert!(t.sections.iter().any(|s| s.title.contains("XMP") && s.title.contains("Photoshop")));
    assert!(t.sections.iter().any(|s| s.title.contains("ICC profile") && s.title.contains("Photoshop")));
    assert!(t.embedded.iter().any(|(l, b)| l.contains("Photoshop thumbnail") && b == JPEG));
}

#[test]
fn photoshop_junk_is_reported() {
    let mut b = res(0x03F0, "", b"\x02hi");
    b.extend(b"JUNKJUNKJUNKJUNK");
    let t = read(&Payloads { photoshop: vec![b], ..Default::default() });
    let s = sec(&t, "Photoshop");
    assert_eq!(s.tables[0].rows.len(), 1);
    assert!(has_row(s, "Problem").unwrap().contains("no 8BIM"));
}

#[test]
fn tiff_tags_carrying_xmp_and_iptc_are_read() {
    let le = true;
    let es = vec![byte(0x2BC, XMP.as_bytes()), byte(0x83BB, &iptc_block()), ascii(0x10F, "Acme")];
    let mut data = header(le, 8);
    data.extend(ifd(le, &es, 8, 0));
    let mut p = payload_exif(data);
    p.tiff_file = true;
    let t = read(&p);
    assert!(t.sections.iter().any(|s| s.title.contains("XMP") && s.title.contains("TIFF")));
    assert!(t.sections.iter().any(|s| s.title.contains("IPTC") && s.title.contains("TIFF")));
}

// ---- C2PA ----

fn bx(typ: &[u8; 4], content: &[u8]) -> Vec<u8> {
    let mut v = ((8 + content.len()) as u32).to_be_bytes().to_vec();
    v.extend(typ);
    v.extend(content);
    v
}
fn jumb(uuid4: &[u8; 4], label: &str, kids: &[Vec<u8>]) -> Vec<u8> {
    let mut d = uuid4.to_vec();
    d.extend([0x00, 0x11, 0x00, 0x10, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71]);
    d.push(0x03);
    d.extend(label.as_bytes());
    d.push(0);
    let mut c = bx(b"jumd", &d);
    for k in kids {
        c.extend(k);
    }
    bx(b"jumb", &c)
}
fn cb_head(major: u8, n: u64) -> Vec<u8> {
    if n < 24 {
        vec![(major << 5) | n as u8]
    } else if n < 256 {
        vec![(major << 5) | 24, n as u8]
    } else {
        let mut v = vec![(major << 5) | 25];
        v.extend((n as u16).to_be_bytes());
        v
    }
}
fn cb_text(s: &str) -> Vec<u8> {
    [cb_head(3, s.len() as u64), s.as_bytes().to_vec()].concat()
}
fn cb_bytes(b: &[u8]) -> Vec<u8> {
    [cb_head(2, b.len() as u64), b.to_vec()].concat()
}
fn cb_map(pairs: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
    let mut v = cb_head(5, pairs.len() as u64);
    for (k, x) in pairs {
        v.extend(k);
        v.extend(x);
    }
    v
}
fn cb_arr(items: &[Vec<u8>]) -> Vec<u8> {
    let mut v = cb_head(4, items.len() as u64);
    for i in items {
        v.extend(i);
    }
    v
}
fn t(s: &str) -> Vec<u8> {
    cb_text(s)
}
fn der(tag: u8, c: &[u8]) -> Vec<u8> {
    let mut v = vec![tag];
    if c.len() < 128 {
        v.push(c.len() as u8);
    } else {
        v.extend([0x82, (c.len() >> 8) as u8, c.len() as u8]);
    }
    v.extend(c);
    v
}
fn rdn(oid: &[u8], val: &str) -> Vec<u8> {
    der(0x31, &der(0x30, &[der(0x06, oid), der(0x0C, val.as_bytes())].concat()))
}
fn fake_cert() -> Vec<u8> {
    let name = |cn: &str, o: &str| der(0x30, &[rdn(&[0x55, 4, 3], cn), rdn(&[0x55, 4, 10], o)].concat());
    let tbs = der(
        0x30,
        &[
            der(0xA0, &der(0x02, &[2])),
            der(0x02, &[1]),
            der(0x30, &der(0x06, &[0x2A, 0x86, 0x48])),
            name("Test CA", "Trust Org"),
            der(0x30, &[der(0x17, b"230101000000Z"), der(0x17, b"330101000000Z")].concat()),
            name("Test Signer", "Signing Org"),
            der(0x30, &[]),
        ]
        .concat(),
    );
    der(0x30, &[tbs, der(0x30, &[]), der(0x03, &[0, 1])].concat())
}

fn manifest(actions: Vec<u8>, claim_gen: &str, extra: Vec<Vec<u8>>) -> Vec<u8> {
    let sig = cb_arr(&[
        cb_bytes(&cb_map(&[(vec![0x01], vec![0x26])])),
        cb_map(&[(t("x5chain"), cb_arr(&[cb_bytes(&fake_cert())]))]),
        vec![0xF6],
        cb_bytes(&[1, 2, 3]),
    ]);
    let sig = [vec![0xD8, 18], sig].concat();
    let claim = cb_map(&[
        (t("claim_generator"), t(claim_gen)),
        (t("claim_generator_info"), cb_arr(&[cb_map(&[(t("name"), t(claim_gen)), (t("version"), t("1.2"))])])),
        (t("dc:title"), t("pic.jpg")),
        (t("alg"), t("sha256")),
    ]);
    let mut assertions = vec![jumb(b"json", "c2pa.actions", &[bx(b"cbor", &actions)])];
    assertions.extend(extra);
    jumb(
        b"c2ma",
        "urn:uuid:1234",
        &[jumb(b"c2as", "c2pa.assertions", &assertions), jumb(b"c2cl", "c2pa.claim", &[bx(b"cbor", &claim)]), jumb(b"c2cs", "c2pa.signature", &[bx(b"cbor", &sig)])],
    )
}

fn actions(action: &str, source: Option<&str>, agent: Option<&str>) -> Vec<u8> {
    let mut a = vec![(t("action"), t(action))];
    if let Some(s) = source {
        a.push((t("digitalSourceType"), t(&format!("http://cv.iptc.org/newscodes/digitalsourcetype/{s}"))));
    }
    if let Some(g) = agent {
        a.push((t("softwareAgent"), cb_map(&[(t("name"), t(g))])));
    }
    cb_map(&[(t("actions"), cb_arr(&[cb_map(&a)]))])
}

fn store(manifests: Vec<Vec<u8>>) -> Vec<u8> {
    jumb(b"c2pa", "c2pa", &manifests)
}

#[test]
fn c2pa_structure_signer_and_generated() {
    let m = manifest(actions("c2pa.created", Some("trainedAlgorithmicMedia"), Some("Adobe Firefly")), "Adobe Firefly", vec![]);
    let t = read(&Payloads { jumbf: vec![store(vec![m])], ..Default::default() });
    let s = sec(&t, "Content credentials");
    assert!(has_row(s, "Content credentials").unwrap().contains("carries C2PA"));
    assert_eq!(has_row(s, "Manifests").unwrap(), "1");
    assert_eq!(has_row(s, "Claim generator (1)").unwrap(), "Adobe Firefly 1.2");
    assert!(has_row(s, "Signed by (1)").unwrap().contains("CN=Test Signer"));
    assert!(has_row(s, "Signed by (1)").unwrap().contains("O=Signing Org"));
    assert!(has_row(s, "Certificate issuer (1)").unwrap().contains("CN=Test CA"));
    assert_eq!(has_row(s, "Certificate valid (1)").unwrap(), "2023-01-01 00:00:00 UTC – 2033-01-01 00:00:00 UTC");
    assert!(has_row(s, "Signature algorithm (1)").unwrap().starts_with("ES256"));
    assert!(has_row(s, "Verification").unwrap().contains("list of authorities"));
    let st = tab(s, "JUMBF boxes");
    assert!(st.rows.iter().any(|r| r[0].trim() == "c2pa.actions"));
    assert!(st.rows.iter().any(|r| r[0].trim() == "c2pa.signature"));
    let a = tab(s, "C2PA assertions");
    assert_eq!(a.rows[0][1], "c2pa.actions");
    assert!(a.rows[0][3].contains("trainedAlgorithmicMedia"));
    let ai = t.ai.unwrap();
    assert_eq!(ai.kind, AiKind::Generated);
    assert!(ai.evidence.iter().any(|e| e.contains("trainedAlgorithmicMedia") && e.contains("Adobe Firefly")), "{:?}", ai.evidence);
}

#[test]
fn c2pa_edited_and_generated_wins() {
    let edit = manifest(actions("c2pa.edited", Some("compositeWithTrainedAlgorithmicMedia"), None), "Some Editor", vec![]);
    let t = read(&Payloads { jumbf: vec![store(vec![edit.clone()])], ..Default::default() });
    assert_eq!(t.ai.as_ref().unwrap().kind, AiKind::Edited);
    let gen_m = manifest(actions("c2pa.created", Some("algorithmicMedia"), None), "X", vec![]);
    let t = read(&Payloads { jumbf: vec![store(vec![edit, gen_m])], ..Default::default() });
    let ai = t.ai.clone().unwrap();
    assert_eq!(ai.kind, AiKind::Generated);
    assert!(ai.evidence.len() >= 2);
    assert_eq!(sec(&t, "Content credentials").tables.iter().filter(|x| x.title.contains("Claim of manifest")).count(), 2);
}

#[test]
fn c2pa_created_with_generative_agent_and_openai_claim() {
    let m = manifest(actions("c2pa.created", None, Some("DALL·E 3")), "Some App", vec![]);
    let t = read(&Payloads { jumbf: vec![store(vec![m])], ..Default::default() });
    assert_eq!(t.ai.unwrap().kind, AiKind::Generated);
    let m = manifest(actions("c2pa.opened", None, None), "OpenAI", vec![]);
    let t = read(&Payloads { jumbf: vec![store(vec![m])], ..Default::default() });
    let ai = t.ai.unwrap();
    assert!(ai.evidence[0].contains("OpenAI"));
}

#[test]
fn c2pa_training_assertion_is_not_evidence_and_camera_is_clean() {
    let training = jumb(b"cbor", "c2pa.training-mining", &[bx(b"cbor", &cb_map(&[(t("entries"), cb_map(&[(t("c2pa.ai_generative_training"), cb_map(&[(t("use"), t("notAllowed"))]))]))]))]);
    let m = manifest(actions("c2pa.created", Some("digitalCapture"), Some("Acme Camera")), "Acme Camera", vec![training]);
    let t = read(&Payloads { jumbf: vec![store(vec![m])], ..Default::default() });
    assert!(t.ai.is_none(), "{:?}", t.ai);
    assert!(t.sections.iter().all(|s| s.title != "AI indicators"));
    // Photoshop without AI.
    let m = manifest(actions("c2pa.edited", None, Some("Adobe Photoshop 25.1")), "Adobe_Photoshop", vec![]);
    let t = read(&Payloads { jumbf: vec![store(vec![m])], ..Default::default() });
    assert!(t.ai.is_none(), "{:?}", t.ai);
}

#[test]
fn c2pa_generative_fill_is_edited() {
    let a = cb_map(&[(t("actions"), cb_arr(&[cb_map(&[(t("action"), t("c2pa.edited")), (t("description"), t("Used Generative Fill")), (t("softwareAgent"), t("Adobe Photoshop"))])]))]);
    let m = manifest(a, "Adobe Photoshop", vec![]);
    let t = read(&Payloads { jumbf: vec![store(vec![m])], ..Default::default() });
    let ai = t.ai.unwrap();
    assert_eq!(ai.kind, AiKind::Edited);
    assert!(ai.evidence[0].contains("Generative Fill"));
}

#[test]
fn c2pa_json_assertion_and_damage() {
    let json = br#"{"actions":[{"action":"c2pa.created","digitalSourceType":"http://cv.iptc.org/newscodes/digitalsourcetype/trainedAlgorithmicMedia"}]}"#;
    let m = jumb(b"c2ma", "urn:x", &[jumb(b"c2as", "c2pa.assertions", &[jumb(b"json", "c2pa.actions.v2", &[bx(b"json", json)])])]);
    let t = read(&Payloads { jumbf: vec![store(vec![m])], ..Default::default() });
    assert_eq!(t.ai.unwrap().kind, AiKind::Generated);
    // Cut in the middle.
    let mut s = store(vec![manifest(actions("c2pa.created", None, None), "X", vec![])]);
    s.truncate(s.len() / 2);
    let t = read(&Payloads { jumbf: vec![s], ..Default::default() });
    assert!(t.sections.iter().any(|s| s.title.contains("Content credentials")));
    let t = read(&Payloads { jumbf: vec![vec![1, 2, 3, 4, 5, 6, 7, 8, 9]], ..Default::default() });
    assert!(has_row(sec(&t, "Content credentials"), "Problem").is_some());
}

#[test]
fn cbor_decoder_handles_the_types() {
    // {"a": [1, -2, 1.5, true, null, h'00'], "b": 300, 55799(...)}
    let mut d = cb_map(&[(t("a"), cb_arr(&[vec![1], vec![0x21], vec![0xF9, 0x3E, 0x00], vec![0xF5], vec![0xF6], cb_bytes(&[0])])), (t("b"), cb_head(0, 300))]);
    let v = c2pa::cbor(&d).unwrap();
    assert_eq!(v.show(200), "{a: [1, -2, 1.5, true, null, h'00' (1 bytes)], b: 300}");
    // Indefinite-length array and text.
    d = vec![0x9F, 0x01, 0x7F, 0x61, b'x', 0x61, b'y', 0xFF, 0xFF];
    assert_eq!(c2pa::cbor(&d).unwrap().show(100), "[1, \"xy\"]");
    assert!(c2pa::cbor(&[0xA1, 0x61]).is_none());
}

// ---- AI evidence from texts, XMP, IPTC, EXIF ----

fn texts(items: &[(&str, &str)]) -> Payloads {
    Payloads { texts: items.iter().map(|(k, v)| ("PNG text".to_string(), k.to_string(), v.to_string())).collect(), ..Default::default() }
}

#[test]
fn ai_from_generator_text_fields() {
    let a1111 = "a cat\nNegative prompt: blurry\nSteps: 20, Sampler: Euler a, CFG scale: 7, Seed: 1, Size: 512x512, Model hash: abc123";
    let t = read(&texts(&[("parameters", a1111)]));
    let ai = t.ai.unwrap();
    assert_eq!(ai.kind, AiKind::Generated);
    assert!(ai.evidence[0].contains("parameters") && ai.evidence[0].contains("Stable Diffusion"));
    let comfy = r#"{"3": {"class_type": "KSampler", "inputs": {"seed": 1}}}"#;
    assert_eq!(read(&texts(&[("prompt", comfy), ("workflow", "{\"nodes\": []}")])).ai.unwrap().kind, AiKind::Generated);
    assert_eq!(read(&texts(&[("Dream", "\"a cat\" -s50 -S1")])).ai.unwrap().kind, AiKind::Generated);
    assert_eq!(read(&texts(&[("sd-metadata", "{}")])).ai.unwrap().kind, AiKind::Generated);
    assert_eq!(read(&texts(&[("Software", "NovelAI")])).ai.unwrap().kind, AiKind::Generated);
    let nai = r#"{"prompt": "x", "steps": 28, "uc": "bad"}"#;
    assert_eq!(read(&texts(&[("Comment", nai)])).ai.unwrap().kind, AiKind::Generated);
    let mj = "a fox --v 6 Job ID: 123e4567-e89b-12d3-a456-426614174000";
    assert_eq!(read(&texts(&[("Description", mj)])).ai.unwrap().kind, AiKind::Generated);
    assert_eq!(read(&texts(&[("Software", "Stable Diffusion 2.1")])).ai.unwrap().kind, AiKind::Generated);
}

#[test]
fn ai_not_marked_for_ordinary_pictures() {
    for items in [
        vec![("Software", "Adobe Photoshop 25.0"), ("Comment", "Taken in the garden")],
        vec![("Description", "La imagen del día: flux capacitor repair"), ("Comment", "Steps to reproduce: open it")],
        vec![("Title", "Imagen de la playa"), ("Author", "Ann")],
        vec![("parameters", "just a note")],
        vec![("prompt", "{\"a\": 1}")],
        vec![("Software", "GIMP 2.10")],
    ] {
        let t = read(&texts(&items));
        assert!(t.ai.is_none(), "{items:?} -> {:?}", t.ai);
    }
    // An ordinary camera JPEG: EXIF, XMP, IPTC, ICC all without AI.
    let p = Payloads { exif: vec![full_exif(true)], xmp: vec![XMP.to_string()], iptc: vec![iptc_block()], icc: Some(icc_profile()), ..Default::default() };
    assert!(read(&p).ai.is_none());
}

fn xmp_with(extra: &str) -> String {
    format!(
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:Iptc4xmpExt="http://iptc.org/std/Iptc4xmpExt/2008-02-29/" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:xmpMM="http://ns.adobe.com/xap/1.0/mm/" xmlns:stEvt="http://ns.adobe.com/xap/1.0/sType/ResourceEvent#" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/">{extra}</rdf:Description></rdf:RDF></x:xmpmeta>"#
    )
}

#[test]
fn ai_from_xmp() {
    let src = |s: &str| xmp_with(&format!("<Iptc4xmpExt:DigitalSourceType>http://cv.iptc.org/newscodes/digitalsourcetype/{s}</Iptc4xmpExt:DigitalSourceType>"));
    let t = read(&Payloads { xmp: vec![src("compositeWithTrainedAlgorithmicMedia")], ..Default::default() });
    let ai = t.ai.unwrap();
    assert_eq!(ai.kind, AiKind::Edited);
    assert!(ai.evidence[0].contains("compositeWithTrainedAlgorithmicMedia"));
    assert_eq!(read(&Payloads { xmp: vec![src("trainedAlgorithmicMedia")], ..Default::default() }).ai.unwrap().kind, AiKind::Generated);
    assert_eq!(read(&Payloads { xmp: vec![src("algorithmicallyEnhanced")], ..Default::default() }).ai.unwrap().kind, AiKind::Edited);
    assert_eq!(read(&Payloads { xmp: vec![src("compositeSynthetic")], ..Default::default() }).ai.unwrap().kind, AiKind::Edited);
    assert!(read(&Payloads { xmp: vec![src("digitalCapture")], ..Default::default() }).ai.is_none());
    // As an attribute, too.
    let attr = xmp_with("").replace("rdf:about=\"\"", "rdf:about=\"\" Iptc4xmpExt:DigitalSourceType=\"http://cv.iptc.org/newscodes/digitalsourcetype/trainedAlgorithmicMedia\"");
    assert_eq!(read(&Payloads { xmp: vec![attr], ..Default::default() }).ai.unwrap().kind, AiKind::Generated);
    // Generators named in the creator tool; Photoshop alone isn't one.
    let t = read(&Payloads { xmp: vec![xmp_with("<xmp:CreatorTool>Midjourney</xmp:CreatorTool>")], ..Default::default() });
    assert_eq!(t.ai.unwrap().kind, AiKind::Generated);
    assert!(read(&Payloads { xmp: vec![xmp_with("<xmp:CreatorTool>Adobe Photoshop 25.3 (Macintosh)</xmp:CreatorTool>")], ..Default::default() }).ai.is_none());
    // Generative Fill in the history.
    let hist = "<xmpMM:History><rdf:Seq><rdf:li rdf:parseType=\"Resource\"><stEvt:action>produced</stEvt:action><stEvt:parameters>Generative Fill</stEvt:parameters></rdf:li></rdf:Seq></xmpMM:History>";
    let t = read(&Payloads { xmp: vec![xmp_with(hist)], ..Default::default() });
    assert_eq!(t.ai.unwrap().kind, AiKind::Edited);
    // Midjourney description.
    let d = "<dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">a fox Job ID: 123e4567-e89b-12d3-a456-426614174000</rdf:li></rdf:Alt></dc:description>";
    assert_eq!(read(&Payloads { xmp: vec![xmp_with(d)], ..Default::default() }).ai.unwrap().kind, AiKind::Generated);
    // A user's caption mentioning it isn't history.
    let d = "<dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">I never used generative fill</rdf:li></rdf:Alt></dc:description>";
    assert!(read(&Payloads { xmp: vec![xmp_with(d)], ..Default::default() }).ai.is_none());
    // Generated beats edited.
    let both = xmp_with(&format!("{hist}<xmp:CreatorTool>Midjourney</xmp:CreatorTool>"));
    let t = read(&Payloads { xmp: vec![both], ..Default::default() });
    let ai = t.ai.clone().unwrap();
    assert_eq!(ai.kind, AiKind::Generated);
    assert!(ai.evidence.len() >= 2);
    let s = sec(&t, "AI indicators");
    assert_eq!(has_row(s, "Verdict").unwrap(), "AI Generated");
    assert!(has_row(s, "Evidence 1").is_some());
    assert!(has_row(s, "Note").unwrap().contains("SynthID"));
}

#[test]
fn ai_from_iptc_and_exif() {
    let mut b = dataset(2, 120, b"a fox --v 6 Job ID: 123e4567-e89b-12d3-a456-426614174000");
    b.extend(dataset(2, 65, b"Midjourney"));
    let t = read(&Payloads { iptc: vec![b], ..Default::default() });
    assert_eq!(t.ai.unwrap().kind, AiKind::Generated);
    let t = read(&Payloads { iptc: vec![dataset(2, 12, b"http://cv.iptc.org/newscodes/digitalsourcetype/compositeSynthetic")], ..Default::default() });
    assert_eq!(t.ai.unwrap().kind, AiKind::Edited);
    // EXIF Software naming a generator, and A1111 parameters in UserComment.
    let le = true;
    let mut data = header(le, 8);
    data.extend(ifd(le, &[ascii(0x131, "DALL-E 3")], 8, 0));
    let t = read(&payload_exif(data));
    let ai = t.ai.unwrap();
    assert!(ai.evidence[0].starts_with("EXIF"));
    let uc = [b"ASCII\0\0\0".as_slice(), b"a cat\nSteps: 20, Sampler: Euler a, Seed: 5"].concat();
    let mut data = header(le, 8);
    data.extend(ifd(le, &[undef(0x9286, uc)], 8, 0));
    assert_eq!(read(&payload_exif(data)).ai.unwrap().kind, AiKind::Generated);
}

#[test]
fn generator_word_matching() {
    assert_eq!(ai::generator_name("Made with Midjourney v6"), Some("Midjourney"));
    assert_eq!(ai::generator_name("DALL·E 3"), Some("DALL·E"));
    assert_eq!(ai::generator_name("Adobe Photoshop"), None);
    assert_eq!(ai::generator_name("Adobe Firefly 2"), Some("Adobe Firefly"));
    assert_eq!(ai::generator_name("Imagen"), None);
    assert_eq!(ai::generator_name("Google Imagen 3"), Some("Google Imagen"));
    assert_eq!(ai::generator_name("flux capacitor"), None);
    assert_eq!(ai::generator_name("FLUX.1 [dev]"), Some("FLUX"));
    assert_eq!(ai::generator_name("midjourneyish"), None);
    assert_eq!(ai::source_type("http://cv.iptc.org/newscodes/digitalsourcetype/trainedAlgorithmicMedia").unwrap().0, AiKind::Generated);
    assert!(ai::source_type("digitalCapture").is_none());
    assert!(ai::midjourney_job("x Job ID: 123e4567-e89b-12d3-a456-426614174000"));
    assert!(!ai::midjourney_job("Job ID: 12"));
}

#[test]
fn nothing_in_nothing_out() {
    let t = read(&Payloads::default());
    assert_eq!(t, Tags::default());
}

#[test]
fn summary_rows_are_in_order_and_complete() {
    let t = read(&payload_exif(full_exif(true)));
    let keys: Vec<&str> = t.summary.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(keys, ["Camera", "Lens", "Taken", "Exposure", "Software"]);
}

// ---- C2PA signatures checked, with test keys (see c2pa_test_keys.rs: made with openssl, published, trusted by nothing) ----

mod signed {
    use super::super::c2pa_test_keys::*;
    use super::*;

    fn claim_bytes() -> Vec<u8> {
        cb_map(&[(t("claim_generator"), t("Test signer")), (t("dc:title"), t("signed.jpg")), (t("alg"), t("sha256"))])
    }

    /// The COSE_Sign1 for a claim, signed by `sign`, with these certificates, as a manifest's claim signature holds it.
    fn cose(alg: i8, protected_extra: bool, certs: &[Vec<u8>], claim: &[u8], sign: impl FnOnce(&[u8]) -> Vec<u8>) -> Vec<u8> {
        let _ = protected_extra;
        // The protected header is {1: alg}; alg is negative, so CBOR writes it as 0x20 + (-1 - alg).
        let negative = (-1 - i16::from(alg)) as u8;
        let protected = cb_map(&[(vec![0x01], if negative < 24 { vec![0x20 | negative] } else { vec![0x38, negative] })]);
        let mut tbs = vec![0x84, 0x6A];
        tbs.extend(b"Signature1");
        tbs.extend(cb_bytes(&protected));
        tbs.push(0x40);
        tbs.extend(cb_bytes(claim));
        let signature = sign(&tbs);
        let chain = cb_arr(&certs.iter().map(|c| cb_bytes(c)).collect::<Vec<_>>());
        let sig = cb_arr(&[cb_bytes(&protected), cb_map(&[(t("x5chain"), chain)]), vec![0xF6], cb_bytes(&signature)]);
        [vec![0xD8, 18], sig].concat()
    }

    fn manifest_with(claim: &[u8], sig: &[u8]) -> Vec<u8> {
        jumb(
            b"c2ma",
            "urn:uuid:signed",
            &[
                jumb(b"c2as", "c2pa.assertions", &[jumb(b"json", "c2pa.actions", &[bx(b"cbor", &actions("c2pa.created", None, None))])]),
                jumb(b"c2cl", "c2pa.claim", &[bx(b"cbor", claim)]),
                jumb(b"c2cs", "c2pa.signature", &[bx(b"cbor", sig)]),
            ],
        )
    }

    fn row_of(t: &Tags, key: &str) -> String {
        has_row(sec(t, "Content credentials"), key).unwrap_or_else(|| panic!("no row {key}"))
    }

    fn p256_sign(message: &[u8]) -> Vec<u8> {
        use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
        let rng = ring::rand::SystemRandom::new();
        let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &unhex(LEAF_KEY_PKCS8), &rng).expect("the test key");
        pair.sign(&rng, message).unwrap().as_ref().to_vec()
    }

    fn read_manifest(claim: &[u8], sig: &[u8]) -> Tags {
        read(&Payloads { jumbf: vec![store(vec![manifest_with(claim, sig)])], ..Default::default() })
    }

    #[test]
    fn a_manifest_signed_in_the_test_verifies_with_its_chain() {
        let claim = claim_bytes();
        let sig = cose(-7, false, &[unhex(LEAF_CERT), unhex(ROOT_CERT)], &claim, p256_sign);
        let tags = read_manifest(&claim, &sig);
        let said = row_of(&tags, "Signature check (1)");
        assert!(said.starts_with("Valid: signed by Limoniter test signer (test key only)"), "{said}");
        assert!(said.contains("Not checked against a trust list"), "{said}");
        let chain = row_of(&tags, "Certificate chain check (1)");
        assert!(chain.contains("2 certificate(s)") && chain.contains("Limoniter test root"), "{chain}");
        assert!(chain.contains("Not checked against a trust list"), "{chain}");
    }

    #[test]
    fn a_changed_claim_or_signature_is_refused() {
        let claim = claim_bytes();
        let sig = cose(-7, false, &[unhex(LEAF_CERT), unhex(ROOT_CERT)], &claim, p256_sign);
        // The claim as it is in the file differs from what was signed.
        let mut changed = claim.clone();
        let at = changed.len() - 3;
        changed[at] ^= 1;
        let said = row_of(&read_manifest(&changed, &sig), "Signature check (1)");
        assert!(said.starts_with("Does NOT match"), "{said}");
        // One bit of the signature itself.
        let mut bad = sig.clone();
        let last = bad.len() - 1;
        bad[last] ^= 1;
        let said = row_of(&read_manifest(&claim, &bad), "Signature check (1)");
        assert!(said.starts_with("Does NOT match"), "{said}");
        // Signed by a different key than the certificate's.
        let other = cose(-7, false, &[unhex(LEAF_CERT)], &claim, |m| {
            use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
            let rng = ring::rand::SystemRandom::new();
            let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng).unwrap().sign(&rng, m).unwrap().as_ref().to_vec()
        });
        let said = row_of(&read_manifest(&claim, &other), "Signature check (1)");
        assert!(said.starts_with("Does NOT match"), "{said}");
    }

    #[test]
    fn the_chain_is_checked_link_by_link() {
        let claim = claim_bytes();
        // A chain whose top isn't what signed the leaf.
        let sig = cose(-7, false, &[unhex(LEAF_CERT), unhex(OTHER_ROOT_CERT)], &claim, p256_sign);
        let tags = read_manifest(&claim, &sig);
        assert!(row_of(&tags, "Signature check (1)").starts_with("Valid"), "the claim itself still matches the leaf's key");
        assert!(row_of(&tags, "Certificate chain check (1)").contains("Certificate 1 is NOT signed"), "{}", row_of(&tags, "Certificate chain check (1)"));
        // The leaf alone: signed by an issuer that isn't in the file.
        let sig = cose(-7, false, &[unhex(LEAF_CERT)], &claim, p256_sign);
        let chain = row_of(&read_manifest(&claim, &sig), "Certificate chain check (1)");
        assert!(chain.contains("whose certificate isn't in the file") && chain.contains("Limoniter test root"), "{chain}");
    }

    #[test]
    fn es512_signed_with_a_p521_certificate_verifies() {
        use p521::ecdsa::{Signature as P521Signature, SigningKey, signature::Signer};
        let claim = claim_bytes();
        let key = SigningKey::from_slice(&unhex(P521_SECRET)).unwrap();
        let sig = cose(-36, false, &[unhex(P521_CERT)], &claim, |m| {
            let s: P521Signature = key.sign(m);
            s.to_bytes().to_vec()
        });
        let tags = read_manifest(&claim, &sig);
        assert!(row_of(&tags, "Signature check (1)").starts_with("Valid: signed by Limoniter test P-521 signer"), "{}", row_of(&tags, "Signature check (1)"));
        // The certificate signs itself with ECDSA over SHA-512 in P-521: a one-certificate chain that ends at itself.
        let chain = row_of(&tags, "Certificate chain check (1)");
        assert!(chain.contains("1 certificate(s)") && chain.contains("own certificate"), "{chain}");
        let mut bad = sig.clone();
        let last = bad.len() - 1;
        bad[last] ^= 1;
        assert!(row_of(&read_manifest(&claim, &bad), "Signature check (1)").starts_with("Does NOT match"));
    }

    #[test]
    fn what_cant_be_checked_is_said() {
        let claim = claim_bytes();
        // An algorithm this doesn't know.
        let sig = cose(-99, false, &[unhex(LEAF_CERT)], &claim, |_| vec![0; 64]);
        assert!(row_of(&read_manifest(&claim, &sig), "Signature check (1)").starts_with("Not checked"));
        // No certificate at all.
        let sig = cose(-7, false, &[], &claim, |_| vec![0; 64]);
        assert!(row_of(&read_manifest(&claim, &sig), "Signature check (1)").contains("no readable signing certificate"));
    }
}

// ---- maker notes' scrambled blocks, read back ----

mod scrambled {
    use super::super::makernote_decode::{nikon_crypt, sony_decipher, sony_encipher};
    use super::*;

    fn nikon_note(entries: Vec<E>) -> Vec<u8> {
        let mut n = b"Nikon\0\x02\x10\0\0".to_vec();
        n.extend(header(false, 8));
        n.extend(ifd(false, &entries, 8, 0));
        n
    }

    #[test]
    fn nikons_cipher_gives_the_known_stream_and_undoes_itself() {
        // The stream for serial 4112233 and shutter count 0x12345, worked out by hand from the published steps.
        let mut zeros = [0u8; 12];
        nikon_crypt(&mut zeros, 4_112_233, 0x12345);
        assert_eq!(zeros, [62, 143, 209, 4, 40, 61, 67, 58, 34, 251, 197, 128]);
        let mut text = *b"hello, Nikon";
        nikon_crypt(&mut text, 4_112_233, 0x12345);
        assert_ne!(&text, b"hello, Nikon");
        nikon_crypt(&mut text, 4_112_233, 0x12345);
        assert_eq!(&text, b"hello, Nikon");
    }

    #[test]
    fn a_nikon_shot_info_block_is_decrypted_with_the_serial_number_and_shutter_count() {
        let encrypted = [127u8, 205, 146, 64, 109, 123, 4, 114, 107, 177, 142, 204];
        let data = with_maker(false, "NIKON CORPORATION", |_| {
            nikon_note(vec![ascii(0x1D, "4112233"), undef(0x91, [b"0208".as_slice(), &encrypted].concat()), long(false, 0xA7, &[0x12345])])
        });
        let tags = read(&payload_exif(data));
        let s = sec(&tags, "Maker notes: Nikon");
        let block = tab(s, "Nikon shot info (decrypted) version 0208");
        assert_eq!(block.rows[0][2], "0208ABCDEFGHIJKL", "{:?}", block.rows);
        assert!(s.rows.iter().any(|(k, v)| k == "Note" && v.contains("decrypted") && v.contains("74565")), "{:?}", s.rows);
    }

    /// A lens data block as a camera writes it: scrambled after its four bytes of version.
    fn lens_note(version: &[u8; 4], plain: &[u8]) -> Vec<u8> {
        let mut body = plain.to_vec();
        nikon_crypt(&mut body, 4_112_233, 0x12345);
        with_maker(false, "NIKON CORPORATION", |_| {
            nikon_note(vec![ascii(0x1D, "4112233"), long(false, 0xA7, &[0x12345]), undef(0x98, [version.as_slice(), &body].concat())])
        })
    }

    #[test]
    fn nikon_lens_data_is_decrypted_and_named() {
        // 0201: exit pupil 64 (32 mm), AF aperture 24 (f/2), two unnamed, focus position and distance, then from 0x0A
        // the focal length (48: 20 mm), lens id 69, f-stops 84 (7), 20 to 40 mm, f/2 to f/2.8, MCU 5, f/2.8.
        let plain = [64u8, 24, 0, 0, 0x2C, 80, 48, 69, 84, 48, 72, 24, 36, 5, 36];
        let tags = read(&payload_exif(lens_note(b"0201", &plain)));
        let lens = tab(sec(&tags, "Maker notes: Nikon"), "Nikon lens data (decrypted)");
        for (name, value) in [
            ("ExitPupilPosition", "32 mm"),
            ("AFAperture", "2"),
            ("FocusPosition", "0x2C"),
            ("FocusDistance", "1.00 m"),
            ("FocalLength", "20 mm"),
            ("LensIDNumber", "69"),
            ("LensFStops", "7"),
            ("MinFocalLength", "20 mm"),
            ("MaxFocalLength", "40 mm"),
            ("MaxApertureAtMinFocal", "2"),
            ("MaxApertureAtMaxFocal", "2.8"),
            ("MCUVersion", "5"),
            ("EffectiveMaxAperture", "2.8"),
        ] {
            assert_eq!(row(lens, name)[2], value, "{name}: {:?}", lens.rows);
        }
        assert_eq!(row(lens, "FocalLength")[0], "0x0A");
    }

    #[test]
    fn a_d90s_lens_data_0204_is_named_a_byte_later() {
        // A Nikon D90's 50 mm f/1.8 lens, as its NEF's lens data decrypts (its EXIF says 50 mm and f/1.8 too); 0204
        // has a byte more before the focus distance.
        let plain = [0x22u8, 0x17, 0x13, 0x09, 0x11, 0x00, 0x47, 0x50, 0x76, 0x58, 0x50, 0x50, 0x14, 0x14, 0x7A, 0x14, 0x16, 0x44, 0x2D, 0x47, 0x10, 0, 0, 0, 0, 0, 0, 0, 0];
        let tags = read(&payload_exif(lens_note(b"0204", &plain)));
        let lens = tab(sec(&tags, "Maker notes: Nikon"), "Nikon lens data (decrypted)");
        for (name, value) in [
            ("LensDataVersion", "0204"),
            ("ExitPupilPosition", "60.2 mm"),
            ("FocusDistance", "0.60 m"),
            ("FocalLength", "50.4 mm"),
            ("LensIDNumber", "118"),
            ("MinFocalLength", "50.4 mm"),
            ("MaxFocalLength", "50.4 mm"),
            ("MaxApertureAtMinFocal", "1.8"),
            ("MaxApertureAtMaxFocal", "1.8"),
            ("MCUVersion", "122"),
            ("EffectiveMaxAperture", "1.8"),
        ] {
            assert_eq!(row(lens, name)[2], value, "{name}: {:?}", lens.rows);
        }
        assert_eq!(row(lens, "FocalLength")[0], "0x0B");
    }

    #[test]
    fn a_colour_balance_0211_is_decrypted_from_byte_284() {
        // As a D90 writes it: bytes 4 to 283 plain zeros, then scrambled; at 300 its white balance levels (R, G, G,
        // B: 256, 508, 299, 256 as 16-bit words), which match its maker note's WB_RBLevels of 508/256 and 299/256.
        let mut later = vec![0u8; 16];
        later.extend([0x01, 0x00, 0x01, 0xFC, 0x01, 0x2B, 0x01, 0x00]);
        later.extend([0u8; 40]);
        nikon_crypt(&mut later, 4_112_233, 0x12345);
        let block = [b"0211".as_slice(), &[0u8; 280], &later].concat();
        let data = with_maker(false, "NIKON CORPORATION", |_| {
            nikon_note(vec![ascii(0x1D, "4112233"), long(false, 0xA7, &[0x12345]), undef(0x97, block.clone())])
        });
        let tags = read(&payload_exif(data));
        let s = sec(&tags, "Maker notes: Nikon");
        let table = tab(s, "Nikon colour balance (decrypted) version 0211");
        let bytes = |at: &str| table.rows.iter().find(|r| r[0] == at).map(|r| r[1].clone()).unwrap_or_default();
        assert!(bytes("0x0120").ends_with("01 00 01 FC"), "{:?}", bytes("0x0120"));
        assert!(bytes("0x0130").starts_with("01 2B 01 00"), "{:?}", bytes("0x0130"));
        assert!(bytes("0x0010").starts_with("00 00 00 00"), "the plain part stays as it is");
        assert!(s.rows.iter().any(|(k, v)| k == "Note" && v.contains("from byte 284")), "{:?}", s.rows);
    }

    #[test]
    fn an_unscrambled_nikon_block_is_shown_as_it_is_and_one_without_a_count_is_left() {
        let data = with_maker(false, "NIKON CORPORATION", |_| nikon_note(vec![ascii(0x1D, "4112233"), long(false, 0xA7, &[1]), undef(0x91, b"0100PLAIN TEXT HERE".to_vec())]));
        let s = read(&payload_exif(data));
        let block = tab(sec(&s, "Maker notes: Nikon"), "version 0100");
        assert!(block.rows[0][2].contains("PLAIN TEXT"));
        // With no shutter count there's nothing to key on: no table is made.
        let data = with_maker(false, "NIKON CORPORATION", |_| nikon_note(vec![undef(0x91, b"0208xxxxxxxxxxxx".to_vec())]));
        let s = read(&payload_exif(data));
        assert!(sec(&s, "Maker notes: Nikon").tables.iter().all(|t| !t.title.contains("decrypted")));
    }

    #[test]
    fn sonys_cipher_is_cubing_modulo_249() {
        let mut bytes = [0u8, 1, 2, 3, 5, 100, 200, 248, 249, 255];
        sony_encipher(&mut bytes);
        assert_eq!(bytes, [0, 1, 8, 27, 125, 16, 128, 248, 249, 255]);
        sony_decipher(&mut bytes);
        assert_eq!(bytes, [0, 1, 2, 3, 5, 100, 200, 248, 249, 255]);
        // Every byte comes back.
        let mut all: Vec<u8> = (0..=255).collect();
        sony_encipher(&mut all);
        sony_decipher(&mut all);
        assert_eq!(all, (0..=255).collect::<Vec<u8>>());
    }

    #[test]
    fn a_sony_enciphered_block_is_deciphered() {
        let le = true;
        let mut block = b"Sony Tag9050 block, plain".to_vec();
        block.extend([0xFF, 0, 7]);
        sony_encipher(&mut block);
        assert_ne!(&block[..4], b"Sony");
        let data = with_maker(le, "SONY", |abs| {
            let mut n = b"SONY DSC \0\0\0".to_vec();
            n.extend(ifd(le, &[undef(0x9050, block.clone())], abs + 12, 0));
            n
        });
        let tags = read(&payload_exif(data));
        let s = sec(&tags, "Maker notes: Sony");
        let t = tab(s, "Sony Tag9050 (deciphered)");
        let text: String = t.rows.iter().map(|r| r[2].clone()).collect();
        assert!(text.starts_with("Sony Tag9050 block, plain"), "{text}");
        assert!(t.rows[1][1].contains("FF 00 07"), "{:?}", t.rows);
    }

    /// A real Nikon file, named in LIMONITER_NIKON (a NEF or a Nikon JPEG): what the scrambled blocks decrypt to.
    #[test]
    #[ignore = "needs a real Nikon file named in LIMONITER_NIKON"]
    fn a_real_nikon_files_blocks_decrypt() {
        let path = std::env::var("LIMONITER_NIKON").expect("LIMONITER_NIKON");
        let bytes = std::fs::read(&path).unwrap();
        let report = crate::image_meta::report(&path, &bytes);
        for s in &report.sections {
            for (k, v) in &s.rows {
                if ["Make", "Model", "FocalLength", "FNumber", "LensModel", "Lens", "LensInfo", "SerialNumber", "ShutterCount", "Note", "LensType", "FocalLengthIn35mmFormat", "MaxApertureValue"].iter().any(|n| k == n) {
                    eprintln!("{} | {k} = {v}", s.title);
                }
            }
            for t in &s.tables {
                if t.title.contains("decrypted") || t.title.contains("Nikon") {
                    eprintln!("== {} / {}", s.title, t.title);
                    for r in t.rows.iter().take(12) {
                        eprintln!("   {r:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn settings_in_makers_notes_are_put_in_words() {
    use super::makernote::{array_value_name, value_name};
    assert_eq!(array_value_name("Canon", 0x1, 20, 3).as_deref(), Some("Aperture-priority AE"));
    assert_eq!(array_value_name("Canon", 0x1, 7, 0).as_deref(), Some("One-shot AF"));
    // Canon writes -1 as 65535 in 16 bits.
    assert_eq!(array_value_name("Canon", 0x1, 3, 65535).as_deref(), Some("n/a"));
    assert_eq!(array_value_name("Canon", 0x1, 2, 100).as_deref(), Some("10 s"));
    assert_eq!(array_value_name("Canon", 0x1, 99, 1), None);
    assert_eq!(value_name("Sony", 0xB047, &[2]).as_deref(), Some("Extra fine"));
    assert_eq!(value_name("Nikon", 0x89, &[0x11]).as_deref(), Some("Continuous, Auto ISO"));
    assert_eq!(value_name("Nikon", 0x89, &[0]).as_deref(), Some("Single frame"));
    assert_eq!(value_name("Fujifilm", 0x1401, &[1536]).as_deref(), Some("Classic Chrome"));
    assert_eq!(value_name("Nikon", 0x1E, &[1, 2]), None, "a list isn't one setting");
    // It reaches the table.
    let le = true;
    let data = with_maker(le, "SONY", |abs| {
        let mut n = b"SONY DSC \0\0\0".to_vec();
        n.extend(ifd(le, &[short(le, 0xB047, &[1]), short(le, 0xB049, &[2])], abs + 12, 0));
        n
    });
    let t = read(&payload_exif(data));
    let (_, m) = maker_table(&t, "Sony");
    assert_eq!(row(m, "JPEGQuality")[4], "Fine");
    assert_eq!(row(m, "ReleaseMode")[4], "Burst");
}

// ---- BigTIFF ----

/// A BigTIFF (8-byte counts and offsets, entries of 20 bytes) with one IFD, in either byte order.
fn bigtiff(le: bool, entries: &[E]) -> Vec<u8> {
    let w16 = |v: u16| if le { v.to_le_bytes() } else { v.to_be_bytes() };
    let w64 = |v: u64| if le { v.to_le_bytes() } else { v.to_be_bytes() };
    let mut out = if le { b"II".to_vec() } else { b"MM".to_vec() };
    out.extend(w16(43));
    out.extend(w16(8));
    out.extend(w16(0));
    out.extend(w64(16));
    let table = 8 + 20 * entries.len() + 8;
    let mut extra: Vec<u8> = Vec::new();
    let mut ifd = w64(entries.len() as u64).to_vec();
    for e in entries {
        ifd.extend(w16(e.tag));
        ifd.extend(w16(e.typ));
        ifd.extend(w64(e.count as u64));
        if e.data.len() <= 8 {
            let mut v = e.data.clone();
            v.resize(8, 0);
            ifd.extend(v);
        } else {
            ifd.extend(w64((16 + table + extra.len()) as u64));
            extra.extend(&e.data);
        }
    }
    ifd.extend(w64(0));
    out.extend(ifd);
    out.extend(extra);
    out
}

#[test]
fn bigtiff_tags_are_read_in_both_byte_orders() {
    for le in [true, false] {
        let es = vec![ascii(0x10F, "Acme"), ascii(0x131, "A long enough software name"), short(le, 0x112, &[6]), E { tag: 0x100, typ: 16, count: 1, data: if le { 5000u64.to_le_bytes().to_vec() } else { 5000u64.to_be_bytes().to_vec() } }];
        let mut p = payload_exif(bigtiff(le, &es));
        p.tiff_file = true;
        let t = read(&p);
        let s = sec(&t, "EXIF / TIFF");
        assert!(has_row(s, "Kind of TIFF").unwrap().starts_with("BigTIFF"), "{le}");
        assert!(has_row(s, "Header").is_none());
        let ifd0 = tab(s, "IFD0");
        assert_eq!(row(ifd0, "Make")[4], "Acme", "{le}");
        assert_eq!(row(ifd0, "Software")[4], "A long enough software name", "{le}");
        assert_eq!(row(ifd0, "0x0100")[4], "5000", "a LONG8 width, {le}");
        assert_eq!(t.orientation, Some(6));
    }
}

#[test]
fn a_broken_bigtiff_header_is_said() {
    let mut d = bigtiff(true, &[ascii(0x10F, "Acme")]);
    d[4] = 4;
    let mut p = payload_exif(d);
    p.tiff_file = true;
    let t = read(&p);
    assert!(has_row(sec(&t, "EXIF / TIFF"), "Problem").unwrap().contains("BigTIFF"));
}
