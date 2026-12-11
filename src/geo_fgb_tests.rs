use super::*;

/// A FlatBuffers builder just big enough to make small test files: tables are written first and the things they
/// point to after them, which the format allows (offsets only run forwards).
struct B {
    v: Vec<u8>,
}

enum Slot {
    U8(u8),
    U16(u16),
    I32(i32),
    U64(u64),
    /// A reference, filled in by `set` once the thing it points to is written.
    Ref,
}

impl B {
    fn new() -> B {
        B { v: vec![0; 4] }
    }

    /// A table with these (field number, value) slots; the places of its references, in order.
    fn table(&mut self, slots: &[(usize, Slot)]) -> (usize, Vec<usize>) {
        let t = self.v.len();
        self.v.extend([0; 4]);
        let fields = slots.iter().map(|(i, _)| i + 1).max().unwrap_or(0);
        let mut offsets = vec![0u16; fields];
        let mut refs = Vec::new();
        for (i, slot) in slots {
            offsets[*i] = (self.v.len() - t) as u16;
            match slot {
                Slot::U8(x) => self.v.push(*x),
                Slot::U16(x) => self.v.extend(x.to_le_bytes()),
                Slot::I32(x) => self.v.extend(x.to_le_bytes()),
                Slot::U64(x) => self.v.extend(x.to_le_bytes()),
                Slot::Ref => {
                    refs.push(self.v.len());
                    self.v.extend([0; 4]);
                }
            }
        }
        let table_len = self.v.len() - t;
        let vtable = self.v.len();
        self.v.extend(((4 + 2 * fields) as u16).to_le_bytes());
        self.v.extend((table_len as u16).to_le_bytes());
        for o in offsets {
            self.v.extend(o.to_le_bytes());
        }
        let soffset = t as i32 - vtable as i32;
        self.v[t..t + 4].copy_from_slice(&soffset.to_le_bytes());
        (t, refs)
    }

    fn set(&mut self, at: usize, target: usize) {
        let off = (target - at) as u32;
        self.v[at..at + 4].copy_from_slice(&off.to_le_bytes());
    }

    fn bytes(&mut self, data: &[u8]) -> usize {
        let p = self.v.len();
        self.v.extend((data.len() as u32).to_le_bytes());
        self.v.extend(data);
        p
    }

    fn doubles(&mut self, d: &[f64]) -> usize {
        let p = self.v.len();
        self.v.extend((d.len() as u32).to_le_bytes());
        for x in d {
            self.v.extend(x.to_le_bytes());
        }
        p
    }

    fn uints(&mut self, d: &[u32]) -> usize {
        let p = self.v.len();
        self.v.extend((d.len() as u32).to_le_bytes());
        for x in d {
            self.v.extend(x.to_le_bytes());
        }
        p
    }

    /// A vector of references: its place and the places of the references.
    fn refs(&mut self, n: usize) -> (usize, Vec<usize>) {
        let p = self.v.len();
        self.v.extend((n as u32).to_le_bytes());
        let at = (0..n).map(|i| p + 4 + 4 * i).collect();
        self.v.extend(vec![0; 4 * n]);
        (p, at)
    }

    fn finish(mut self, root: usize) -> Vec<u8> {
        self.v[0..4].copy_from_slice(&(root as u32).to_le_bytes());
        self.v
    }
}

/// A geometry table: type, coordinates, optional ends and heights.
fn geometry(kind: u8, xy: &[f64], ends: &[u32], z: &[f64]) -> Vec<u8> {
    let mut b = B::new();
    let mut slots = vec![(6, Slot::U8(kind)), (1, Slot::Ref)];
    if !ends.is_empty() {
        slots.push((0, Slot::Ref));
    }
    if !z.is_empty() {
        slots.push((2, Slot::Ref));
    }
    slots.sort_by_key(|(i, _)| *i);
    let (t, refs) = b.table(&slots);
    let mut r = refs.into_iter();
    // Slots are in field order: ends (0), xy (1), z (2).
    if !ends.is_empty() {
        let p = b.uints(ends);
        b.set(r.next().unwrap(), p);
    }
    let p = b.doubles(xy);
    b.set(r.next().unwrap(), p);
    if !z.is_empty() {
        let p = b.doubles(z);
        b.set(r.next().unwrap(), p);
    }
    b.finish(t)
}

/// A feature: its geometry buffer's own bytes are copied in after it, and its properties.
fn feature(geom: Option<&[u8]>, props: &[u8]) -> Vec<u8> {
    let mut b = B::new();
    let mut slots = Vec::new();
    if geom.is_some() {
        slots.push((0, Slot::Ref));
    }
    slots.push((1, Slot::Ref));
    let (t, refs) = b.table(&slots);
    let mut r = refs.into_iter();
    if let Some(g) = geom {
        // The geometry is a table of its own buffer: copy it in, its root offset made relative to its new place.
        let base = b.v.len();
        b.v.extend_from_slice(&g[4..]);
        let root = u32::from_le_bytes([g[0], g[1], g[2], g[3]]) as usize;
        // Offsets inside it are relative, so moving it whole keeps them; only its table's place moves by 4 less.
        b.set(r.next().unwrap(), base + root - 4);
    }
    let p = b.bytes(props);
    b.set(r.next().unwrap(), p);
    b.finish(t)
}

fn header(kind: u8, count: u64, node_size: u16, crs: i32) -> Vec<u8> {
    let mut b = B::new();
    let (t, refs) = b.table(&[(2, Slot::U8(kind)), (7, Slot::Ref), (8, Slot::U64(count)), (9, Slot::U16(node_size)), (10, Slot::Ref)]);
    // The columns: name (string) and pop (int).
    let (cols, at) = b.refs(2);
    b.set(refs[0], cols);
    for (k, (name, ty)) in [("name", 11u8), ("pop", 5u8)].into_iter().enumerate() {
        let (ct, cr) = b.table(&[(0, Slot::Ref), (1, Slot::U8(ty))]);
        let s = b.bytes(name.as_bytes());
        b.set(cr[0], s);
        b.set(at[k], ct);
    }
    let (ct, _) = b.table(&[(1, Slot::I32(crs))]);
    b.set(refs[1], ct);
    b.finish(t)
}

fn props(name: &str, pop: i32) -> Vec<u8> {
    let mut p = Vec::new();
    p.extend(0u16.to_le_bytes());
    p.extend((name.len() as u32).to_le_bytes());
    p.extend(name.as_bytes());
    p.extend(1u16.to_le_bytes());
    p.extend(pop.to_le_bytes());
    p
}

fn file(header: &[u8], index: usize, features: &[Vec<u8>]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend((header.len() as u32).to_le_bytes());
    out.extend(header);
    out.extend(vec![0; index]);
    for f in features {
        out.extend((f.len() as u32).to_le_bytes());
        out.extend(f);
    }
    out
}

fn sample(node_size: u16, index: usize, crs: i32) -> Vec<u8> {
    let point = feature(Some(&geometry(1, &[13.4, 52.5], &[], &[34.0])), &props("Berlin", 3_600_000));
    // A square with a hole: two rings ending at coordinates 5 and 9.
    let square = geometry(3, &[0.0, 0.0, 10.0, 0.0, 10.0, 10.0, 0.0, 10.0, 0.0, 0.0, 4.0, 4.0, 4.0, 6.0, 6.0, 6.0, 6.0, 4.0, 4.0, 4.0], &[5, 10], &[]);
    let polygon = feature(Some(&square), &props("Square", 7));
    let line = feature(Some(&geometry(2, &[0.0, 0.0, 1.0, 1.0, 2.0, 0.0], &[], &[])), &props("Path", 3));
    file(&header(0, 3, node_size, crs), index, &[point, polygon, line])
}

#[test]
fn a_flatgeobuf_file_is_read_with_its_geometries_and_properties() {
    let found = read(&sample(0, 0, 4326)).unwrap();
    assert_eq!(found.feats.len(), 3);
    assert_eq!(found.feats[0].geom, Some(G::Point(P::xyz(13.4, 52.5, Some(34.0)))));
    assert_eq!(found.feats[0].props["name"], "Berlin");
    assert_eq!(found.feats[0].props["pop"], 3_600_000);
    let Some(G::Polygon(rings)) = &found.feats[1].geom else { panic!("{:?}", found.feats[1].geom) };
    assert_eq!(rings.len(), 2, "outer ring and hole");
    assert_eq!(rings[0].len(), 5);
    assert_eq!(rings[1][1], P::new(4.0, 6.0));
    assert_eq!(found.feats[2].geom, Some(G::Line(vec![P::new(0.0, 0.0), P::new(1.0, 1.0), P::new(2.0, 0.0)])));
    assert!(found.notes.is_empty());
}

#[test]
fn the_index_is_stepped_over() {
    // Three features with nodes of 16: 3 leaves and the root above them, 40 bytes each.
    assert_eq!(index_size(3, 16), 4 * 40);
    assert_eq!(index_size(0, 16), 0);
    assert_eq!(index_size(5, 0), 0, "no index");
    assert_eq!(index_size(100, 16), (100 + 7 + 1) * 40);
    let found = read(&sample(16, 4 * 40, 4326)).unwrap();
    assert_eq!(found.feats.len(), 3);
    assert_eq!(found.feats[0].props["name"], "Berlin");
}

#[test]
fn web_mercator_metres_become_degrees_and_other_systems_are_said() {
    let half = std::f64::consts::PI * 6_378_137.0 / 2.0;
    let metres = feature(Some(&geometry(1, &[half, 0.0], &[], &[])), &props("m", 1));
    let found = read(&file(&header(1, 1, 0, 3857), 0, &[metres])).unwrap();
    let Some(G::Point(p)) = &found.feats[0].geom else { panic!() };
    assert!((p.x - 90.0).abs() < 1e-9 && p.y.abs() < 1e-9);
    let other = read(&sample(0, 0, 27700)).unwrap();
    assert!(other.notes.iter().any(|n| n.contains("27700")), "{:?}", other.notes);
}

#[test]
fn damaged_files_are_refused_and_the_kind_is_known_by_its_first_bytes() {
    assert!(looks_like(&MAGIC) && !looks_like(b"PK\x03\x04junkjunk"));
    assert!(read(b"nope").is_err());
    let mut cut = sample(0, 0, 4326);
    cut.truncate(cut.len() - 5);
    assert!(read(&cut).is_err());
    // The importer picks it by its ending and by its bytes.
    let bytes = sample(0, 0, 4326);
    assert_eq!(crate::geo_formats::sniff("x.fgb", &bytes), Some(crate::geo_formats::Format::FlatGeobuf));
    assert_eq!(crate::geo_formats::sniff("x.bin", &bytes), Some(crate::geo_formats::Format::FlatGeobuf));
    let got = crate::geo_formats::import_files(vec![("places.fgb".into(), bytes)], &Default::default()).unwrap();
    assert_eq!(got.feats.len(), 3);
}
