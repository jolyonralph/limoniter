//! EXIF / TIFF: every IFD (IFD0, Exif, GPS, Interoperability, IFD1 and further, SubIFDs), maker notes, in both byte
//! orders, with the standards' names and the values interpreted.

#![allow(clippy::chunks_exact_to_as_chunks)]

use std::collections::{HashMap, HashSet};

use super::makernote::{self, Maker, Names};
use super::names::*;
use super::{Out, clip, hex, num, table, text_of, utf16};
use crate::i18n::{tf, tr};
use crate::image_meta::{AiKind, Section, Table};

#[derive(Clone, Copy)]
pub enum Kind {
    Tiff,
    Exif,
    Gps,
    Interop,
    Maker(&'static Maker),
    /// An IFD inside a maker note, with its own names (empty: TIFF's).
    Sub(Names),
}

/// Metadata found inside an EXIF block's IFD0 (a TIFF's way of carrying them).
pub enum Inner {
    Xmp(String),
    Iptc(Vec<u8>),
    Photoshop(Vec<u8>),
    Icc(Vec<u8>),
}

#[derive(Clone, Copy)]
struct Rd<'a> {
    d: &'a [u8],
    le: bool,
    /// BigTIFF: 8-byte counts and offsets, entries of 20 bytes.
    big: bool,
}

impl Rd<'_> {
    fn u64(&self, o: usize) -> Option<u64> {
        self.d.get(o..o + 8).map(|b| u64_of(b, self.le))
    }
    /// How many bytes the count of entries takes, an entry takes, and a count or offset inside one takes.
    fn sizes(&self) -> (usize, usize, usize) {
        if self.big { (8, 20, 8) } else { (2, 12, 4) }
    }
    /// The count of entries in an IFD at this place.
    fn entry_count(&self, o: usize) -> Option<usize> {
        if self.big { self.u64(o).map(|n| usize::try_from(n).unwrap_or(usize::MAX)) } else { self.u16(o).map(usize::from) }
    }
    /// A count or an offset, which is 4 bytes in TIFF and 8 in BigTIFF.
    fn word(&self, o: usize) -> Option<u64> {
        if self.big { self.u64(o) } else { self.u32(o).map(u64::from) }
    }
    fn u16(&self, o: usize) -> Option<u16> {
        self.d.get(o..o + 2).map(|b| u16_of(b, self.le))
    }
    fn u32(&self, o: usize) -> Option<u32> {
        self.d.get(o..o + 4).map(|b| u32_of(b, self.le))
    }
}

fn u16_of(b: &[u8], le: bool) -> u16 {
    if le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) }
}
fn u32_of(b: &[u8], le: bool) -> u32 {
    if le { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) }
}
fn u64_of(b: &[u8], le: bool) -> u64 {
    let a: [u8; 8] = b[..8].try_into().unwrap_or([0; 8]);
    if le { u64::from_le_bytes(a) } else { u64::from_be_bytes(a) }
}

pub struct Entry {
    pub tag: u16,
    pub typ: u16,
    pub count: u32,
    pub data: Vec<u8>,
    /// Where the value's bytes are in the whole data.
    pub at: usize,
    pub le: bool,
    pub problem: Option<String>,
}

fn type_size(t: u16) -> usize {
    match t {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 | 13 => 4,
        5 | 10 | 12 | 16 | 17 | 18 => 8,
        _ => 0,
    }
}

fn type_name(t: u16) -> String {
    match t {
        1 => "BYTE".into(),
        2 => "ASCII".into(),
        3 => "SHORT".into(),
        4 => "LONG".into(),
        5 => "RATIONAL".into(),
        6 => "SBYTE".into(),
        7 => "UNDEFINED".into(),
        8 => "SSHORT".into(),
        9 => "SLONG".into(),
        10 => "SRATIONAL".into(),
        11 => "FLOAT".into(),
        12 => "DOUBLE".into(),
        13 => "IFD".into(),
        16 => "LONG8".into(),
        17 => "SLONG8".into(),
        18 => "IFD8".into(),
        n => format!("type {n}"),
    }
}

impl Entry {
    pub fn ints(&self) -> Vec<i64> {
        let d = &self.data;
        let le = self.le;
        match self.typ {
            1 | 7 => d.iter().map(|&b| b as i64).collect(),
            6 => d.iter().map(|&b| b as i8 as i64).collect(),
            3 => d.chunks_exact(2).map(|c| u16_of(c, le) as i64).collect(),
            8 => d.chunks_exact(2).map(|c| u16_of(c, le) as i16 as i64).collect(),
            4 | 13 => d.chunks_exact(4).map(|c| u32_of(c, le) as i64).collect(),
            9 => d.chunks_exact(4).map(|c| u32_of(c, le) as i32 as i64).collect(),
            16 | 18 => d.chunks_exact(8).map(|c| u64_of(c, le) as i64).collect(),
            17 => d.chunks_exact(8).map(|c| u64_of(c, le) as i64).collect(),
            _ => Vec::new(),
        }
    }
    pub fn rats(&self) -> Vec<(i64, i64)> {
        let le = self.le;
        match self.typ {
            5 => self.data.chunks_exact(8).map(|c| (u32_of(&c[..4], le) as i64, u32_of(&c[4..], le) as i64)).collect(),
            10 => self.data.chunks_exact(8).map(|c| (u32_of(&c[..4], le) as i32 as i64, u32_of(&c[4..], le) as i32 as i64)).collect(),
            _ => Vec::new(),
        }
    }
    /// Every numeric value as a float (a zero denominator gives NaN).
    pub fn floats(&self) -> Vec<f64> {
        match self.typ {
            5 | 10 => self.rats().iter().map(|&(n, d)| if d == 0 { f64::NAN } else { n as f64 / d as f64 }).collect(),
            11 => self.data.chunks_exact(4).map(|c| f32::from_bits(u32_of(c, self.le)) as f64).collect(),
            12 => self.data.chunks_exact(8).map(|c| f64::from_bits(u64_of(c, self.le))).collect(),
            _ => self.ints().into_iter().map(|v| v as f64).collect(),
        }
    }
    /// Text up to the first NUL (several NUL-separated strings are joined with " / ").
    pub fn text(&self) -> String {
        let parts: Vec<String> = self
            .data
            .split(|&b| b == 0)
            .filter(|p| !p.is_empty())
            .map(|p| text_of(p).trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
        parts.join(" / ")
    }
    fn first(&self) -> Option<i64> {
        self.ints().first().copied()
    }
    /// The first number, if it fits a `u32`.
    pub fn first_u32(&self) -> Option<u32> {
        self.first().and_then(|v| u32::try_from(v).ok())
    }
}

pub struct Ifd {
    pub title: String,
    pub kind: Kind,
    pub entries: Vec<Entry>,
    pub notes: Vec<String>,
}

impl Ifd {
    /// An entry that was read without trouble, for the decoders of maker notes.
    pub fn entry(&self, tag: u16) -> Option<&Entry> {
        self.get(tag)
    }

    fn get(&self, tag: u16) -> Option<&Entry> {
        self.entries.iter().find(|e| e.tag == tag && e.problem.is_none())
    }
}

struct MakerNote {
    name: String,
    how: String,
    named: bool,
    size: usize,
    ifds: Vec<Ifd>,
    notes: Vec<String>,
    maker: Option<&'static Maker>,
}

struct Walk<'a> {
    d: &'a [u8],
    makers: Vec<MakerNote>,
    notes: Vec<String>,
    seen: HashSet<(usize, usize)>,
    embedded: Vec<(String, Vec<u8>)>,
    make: String,
    total: usize,
}

fn is_ptr(kind: Kind, tag: u16) -> bool {
    matches!(kind, Kind::Tiff | Kind::Exif) && matches!(tag, 0x8769 | 0x8825 | 0xA005 | 0x14A | 0x927C)
}

impl<'a> Walk<'a> {
    #[allow(clippy::too_many_arguments)]
    fn ifd(&mut self, rd: Rd<'a>, base: usize, off: usize, kind: Kind, title: String, chain: Option<u32>, depth: u8, list: &mut Vec<Ifd>) {
        let d = self.d;
        if depth > 6 || self.total > 200 {
            self.notes.push(tf!("{title}: too many nested IFDs, stopped here"));
            return;
        }
        if !self.seen.insert((off, base)) {
            self.notes.push(tf!("{title}: points back to an IFD already read (a loop), skipped"));
            return;
        }
        self.total += 1;
        let (count_size, entry_size, word) = rd.sizes();
        let Some(n) = rd.entry_count(off) else {
            self.notes.push(tf!("{title}: offset {off} is outside the data, not read"));
            return;
        };
        let mut n = n;
        let mut notes = Vec::new();
        let max = d.len().saturating_sub(off + count_size) / entry_size;
        let clipped = n > max;
        if clipped {
            notes.push(tf!("The entry count {n} is more than fits in the data ({max}); read what is there"));
            n = max;
        }
        let mut entries = Vec::with_capacity(n);
        for i in 0..n {
            let e = off + count_size + i * entry_size;
            let (Some(tag), Some(typ), Some(count)) = (rd.u16(e), rd.u16(e + 2), rd.word(e + 4)) else { break };
            let mut entry = Entry { tag, typ, count: u32::try_from(count).unwrap_or(u32::MAX), data: Vec::new(), at: e + 4 + word, le: rd.le, problem: None };
            let ts = type_size(typ);
            if ts == 0 {
                entry.problem = Some(tf!("unknown type {typ}"));
            } else {
                let size = (ts as u64).saturating_mul(count);
                if size <= word as u64 {
                    entry.data = d[e + 4 + word..e + 4 + word + size as usize].to_vec();
                } else {
                    let o = rd.word(e + 4 + word).unwrap_or(0);
                    let start = (base as u64).saturating_add(o);
                    if start.saturating_add(size) > d.len() as u64 {
                        let len = d.len();
                        entry.problem = Some(tf!("value offset {o} (size {size}) is outside the data ({len} bytes)"));
                    } else {
                        entry.at = start as usize;
                        entry.data = d[start as usize..(start + size) as usize].to_vec();
                    }
                }
            }
            entries.push(entry);
        }
        let next = if clipped { None } else { rd.word(off + count_size + n * entry_size) };
        let idx = list.len();
        list.push(Ifd { title: title.clone(), kind, entries, notes });

        // Thumbnail or preview picture inside this IFD.
        {
            let ifd = &list[idx];
            if let (Some(o), Some(l)) = (ifd.get(0x201).and_then(|e| e.first()), ifd.get(0x202).and_then(|e| e.first()))
                && o > 0
                && l > 4
            {
                let start = base + o as usize;
                let end = start + l as usize;
                if end <= d.len() && d[start..].starts_with(&[0xFF, 0xD8]) {
                    let label = if title.starts_with("IFD1") { tr("EXIF thumbnail (IFD1)").to_string() } else { tf!("{title}: preview picture") };
                    self.embedded.push((label, d[start..end].to_vec()));
                } else {
                    list[idx].notes.push(tf!("The JPEG thumbnail (offset {o}, length {l}) is not in the data or isn't a JPEG"));
                }
            }
        }

        // Child IFDs and maker notes.
        struct Ptr {
            tag: u16,
            ints: Vec<i64>,
            at: usize,
            len: usize,
            ok: bool,
        }
        let ptrs: Vec<Ptr> = list[idx]
            .entries
            .iter()
            .filter(|e| match kind {
                Kind::Maker(m) => m.subs.iter().any(|s| s.0 == e.tag),
                _ => is_ptr(kind, e.tag),
            })
            .map(|e| Ptr { tag: e.tag, ints: e.ints(), at: e.at, len: e.data.len(), ok: e.problem.is_none() })
            .collect();
        for p in ptrs {
            if !p.ok {
                continue;
            }
            if let Kind::Maker(m) = kind {
                let Some(&(_, sub_title, names)) = m.subs.iter().find(|s| s.0 == p.tag) else { continue };
                if let Some(&o) = p.ints.first() {
                    let sub = if names.is_empty() { Kind::Tiff } else { Kind::Sub(names) };
                    self.ifd(rd, base, base + o as usize, sub, tr(sub_title).to_string(), None, depth + 1, list);
                }
                continue;
            }
            match p.tag {
                0x8769 => self.child(rd, base, &p.ints, Kind::Exif, "Exif IFD", depth, list),
                0x8825 => self.child(rd, base, &p.ints, Kind::Gps, "GPS IFD", depth, list),
                0xA005 => self.child(rd, base, &p.ints, Kind::Interop, "Interoperability IFD", depth, list),
                0x14A => {
                    for (i, &o) in p.ints.iter().enumerate() {
                        let t = tf!("SubIFD {n}", n = i + 1);
                        self.ifd(rd, base, base + o as usize, Kind::Tiff, t, None, depth + 1, list);
                    }
                }
                0x927C => self.maker_note(rd, p.at, p.len, depth, list),
                _ => {}
            }
        }

        if let (Some(c), Some(next)) = (chain, next)
            && next != 0
        {
            if c >= 8 {
                self.notes.push(tr("More than eight chained IFDs: the rest are not read").to_string());
            } else if (base as u64).saturating_add(next).saturating_add(2) > d.len() as u64 {
                list[idx].notes.push(tf!("The next IFD's offset {next} is outside the data"));
            } else {
                let t = tf!("IFD{n}", n = c + 1);
                self.ifd(rd, base, base + next as usize, Kind::Tiff, t, Some(c + 1), depth, list);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn child(&mut self, rd: Rd<'a>, base: usize, ints: &[i64], kind: Kind, title: &str, depth: u8, list: &mut Vec<Ifd>) {
        if let Some(&o) = ints.first() {
            let off = base + o as usize;
            if off + 2 > self.d.len() {
                self.notes.push(tf!("{title}: offset {o} is outside the data, not read"));
            } else {
                self.ifd(rd, base, off, kind, tr(title).to_string(), None, depth + 1, list);
            }
        }
    }

    fn maker_note(&mut self, rd: Rd<'a>, at: usize, len: usize, depth: u8, _list: &mut [Ifd]) {
        let d = self.d;
        match makernote::detect(d, at, len, &self.make, rd.le) {
            Some(f) => {
                let mut ifds = Vec::new();
                let title = tf!("{name} maker note", name = if f.maker.name.is_empty() { self.make.clone() } else { f.maker.name.to_string() });
                let before = self.notes.len();
                self.ifd(Rd { d, le: f.le, big: false }, f.base, f.ifd, Kind::Maker(f.maker), title, None, depth + 1, &mut ifds);
                let notes: Vec<String> = self.notes.drain(before..).collect();
                let name = if f.maker.name.is_empty() { self.make.clone() } else { f.maker.name.to_string() };
                self.makers.push(MakerNote { name, how: f.how, named: f.named, size: len, ifds, notes, maker: Some(f.maker) });
            }
            None => {
                self.makers.push(MakerNote {
                    name: self.make.clone(),
                    how: tr("layout not recognised").to_string(),
                    named: false,
                    size: len,
                    ifds: Vec::new(),
                    notes: vec![tf!("Not read: the maker note's layout isn't recognised. First bytes: {bytes}", bytes = hex(&d[at..(at + len).min(d.len())], 24))],
                    maker: None,
                });
            }
        }
    }
}

struct Aux {
    offset: HashMap<u16, String>,
    subsec: HashMap<u16, String>,
}

fn name_of(kind: Kind, tag: u16) -> Option<&'static str> {
    match kind {
        Kind::Tiff | Kind::Exif => lookup(EXIF, tag).or_else(|| lookup(TIFF, tag)),
        Kind::Gps => lookup(GPS, tag),
        Kind::Interop => lookup(INTEROP, tag),
        Kind::Maker(m) => lookup(m.tags, tag),
        Kind::Sub(n) => lookup(n, tag),
    }
}

pub fn exposure_time(v: f64) -> String {
    if !v.is_finite() || v <= 0.0 {
        return num(v) + " s";
    }
    if v >= 0.5 {
        return format!("{} s", num((v * 10.0).round() / 10.0));
    }
    format!("1/{} s", (1.0 / v).round() as i64)
}

fn fnumber(v: f64) -> String {
    format!("f/{}", num((v * 10.0).round() / 10.0))
}

fn version_text(e: &Entry) -> Option<String> {
    if e.data.len() == 4 && e.data.iter().all(|b| b.is_ascii_digit()) {
        let s = text_of(&e.data);
        let major = s[..2].trim_start_matches('0');
        return Some(format!("{}.{}", if major.is_empty() { "0" } else { major }, &s[2..]));
    }
    None
}

fn user_comment(e: &Entry) -> String {
    let d = &e.data;
    if d.len() < 8 {
        return text_of(d).trim_matches('\0').to_string();
    }
    let (code, rest) = d.split_at(8);
    let body = match code {
        b"ASCII\0\0\0" => (tr("ASCII").to_string(), text_of(rest).trim_matches(|c| c == '\0' || c == ' ').to_string()),
        b"UNICODE\0" => {
            let (le, rest) = if rest.starts_with(&[0xFF, 0xFE]) {
                (true, &rest[2..])
            } else if rest.starts_with(&[0xFE, 0xFF]) {
                (false, &rest[2..])
            } else {
                (e.le, rest)
            };
            (tr("Unicode").to_string(), utf16(rest, le).trim_matches('\0').to_string())
        }
        b"JIS\0\0\0\0\0" => (tr("JIS").to_string(), text_of(rest).trim_matches('\0').to_string()),
        _ if code.iter().all(|&b| b == 0) => (tr("undefined charset").to_string(), text_of(rest).trim_matches('\0').to_string()),
        _ => (String::new(), text_of(d).trim_matches('\0').to_string()),
    };
    if body.0.is_empty() { body.1 } else { format!("[{}] {}", body.0, body.1) }
}

fn date_text(raw: &str) -> String {
    let b = raw.trim().as_bytes();
    if b.len() == 10 && b[4] == b':' && b[7] == b':' {
        return raw.trim().replace(':', "-");
    }
    if b.len() >= 19 && b[4] == b':' && b[7] == b':' && b[10] == b' ' {
        let s = raw.trim();
        return format!("{}-{}-{}{}", &s[0..4], &s[5..7], &s[8..10], &s[10..]);
    }
    raw.trim().to_string()
}

fn flash_text(v: i64) -> String {
    let mut parts: Vec<String> = Vec::new();
    let fired = v & 1 == 1;
    parts.push(if fired { tr("Flash fired").to_string() } else { tr("Flash did not fire").to_string() });
    match (v >> 3) & 3 {
        1 => parts.push(tr("compulsory flash mode").to_string()),
        2 => parts.push(tr("compulsory flash suppression").to_string()),
        3 => parts.push(tr("auto mode").to_string()),
        _ => {}
    }
    if v & 0x20 != 0 {
        parts.push(tr("no flash function").to_string());
    }
    match (v >> 1) & 3 {
        2 => parts.push(tr("return light not detected").to_string()),
        3 => parts.push(tr("return light detected").to_string()),
        _ => {}
    }
    if v & 0x40 != 0 {
        parts.push(tr("red-eye reduction").to_string());
    }
    parts.join(", ")
}

fn dms(e: &Entry) -> Option<f64> {
    let f = e.floats();
    if f.len() >= 3 && f.iter().all(|v| v.is_finite()) {
        Some(f[0] + f[1] / 60.0 + f[2] / 3600.0)
    } else if f.len() == 1 && f[0].is_finite() {
        Some(f[0])
    } else {
        None
    }
}

fn dms_text(e: &Entry, refs: &str) -> Option<String> {
    let f = e.floats();
    if f.len() >= 3 && f.iter().all(|v| v.is_finite()) {
        Some(format!("{}° {}′ {:.2}″ {}", num(f[0]), num(f[1]), f[2], refs).trim().to_string())
    } else {
        None
    }
}

fn gps_value(e: &Entry, ifd: &Ifd) -> Option<String> {
    let reft = |tag: u16| ifd.get(tag).map(|r| r.text()).unwrap_or_default();
    match e.tag {
        0 => Some(e.ints().iter().map(|v| v.to_string()).collect::<Vec<_>>().join(".")),
        1 | 3 => Some(match e.text().as_str() {
            "N" => tr("North").to_string(),
            "S" => tr("South").to_string(),
            "E" => tr("East").to_string(),
            "W" => tr("West").to_string(),
            o => o.to_string(),
        }),
        2 => dms_text(e, &reft(1)),
        4 => dms_text(e, &reft(3)),
        0x14 => dms_text(e, &reft(0x13)),
        0x16 => dms_text(e, &reft(0x15)),
        5 => Some(if e.first() == Some(1) { tr("Below sea level").to_string() } else { tr("Above sea level").to_string() }),
        6 => {
            let v = *e.floats().first()?;
            let below = ifd.get(5).and_then(|r| r.first()) == Some(1);
            Some(format!("{} m {}", num(v), if below { tr("below sea level") } else { tr("above sea level") }))
        }
        7 => {
            let f = e.floats();
            if f.len() >= 3 {
                Some(format!("{:02}:{:02}:{:05.2} UTC", f[0] as i64, f[1] as i64, f[2]))
            } else {
                None
            }
        }
        9 => Some(match e.text().as_str() {
            "A" => tr("Measurement in progress").to_string(),
            "V" => tr("Measurement interrupted").to_string(),
            o => o.to_string(),
        }),
        0xA => Some(match e.text().as_str() {
            "2" => tr("2-dimensional measurement").to_string(),
            "3" => tr("3-dimensional measurement").to_string(),
            o => o.to_string(),
        }),
        0xC | 0x19 => Some(match e.text().as_str() {
            "K" => tr("km/h (kilometres per hour)").to_string(),
            "M" => tr("mph (miles per hour)").to_string(),
            "N" => tr("knots").to_string(),
            "T" => tr("True north").to_string(),
            o => o.to_string(),
        }),
        0xD => {
            let v = *e.floats().first()?;
            let unit = match reft(0xC).as_str() {
                "M" => "mph",
                "N" => "knots",
                _ => "km/h",
            };
            Some(format!("{} {unit}", num(v)))
        }
        0xE | 0x10 | 0x17 => Some(match e.text().as_str() {
            "T" => tr("True north").to_string(),
            "M" => tr("Magnetic north").to_string(),
            o => o.to_string(),
        }),
        0xF | 0x11 | 0x18 => {
            let v = *e.floats().first()?;
            let r = reft(e.tag - 1);
            Some(format!("{}° {}", num(v), if r == "M" { tr("(magnetic north)") } else { tr("(true north)") }))
        }
        0x1A => {
            let v = *e.floats().first()?;
            let unit = match reft(0x19).as_str() {
                "M" => "miles",
                "N" => "nautical miles",
                _ => "km",
            };
            Some(format!("{} {unit}", num(v)))
        }
        0x1B | 0x1C => Some(user_comment(e)),
        0x1D => Some(date_text(&e.text().replace(' ', ""))),
        0x1E => Some(if e.first() == Some(1) { tr("Differential correction applied").to_string() } else { tr("No correction").to_string() }),
        0x1F => Some(format!("{} m", num(*e.floats().first()?))),
        _ => None,
    }
}

fn simple_enum(tag: u16, v: i64) -> Option<String> {
    let table: &[(i64, &str)] = match tag {
        0xFE | 0xFF => SUBFILE,
        0x103 => COMPRESSION,
        0x106 => PHOTOMETRIC,
        0x107 => THRESHOLDING,
        0x10A => FILL_ORDER,
        0x112 => ORIENTATION,
        0x11C => PLANAR,
        0x128 | 0x9210 | 0xA210 => RESOLUTION_UNIT,
        0x13D => PREDICTOR,
        0x14C => INK_SET,
        0x153 => SAMPLE_FORMAT,
        0x213 => YCBCR_POS,
        0x8822 => EXPOSURE_PROGRAM,
        0x8830 => SENSITIVITY_TYPE,
        0x9207 => METERING,
        0x9208 | 0xC65A | 0xC65B | 0xCD31 => LIGHT_SOURCE,
        0x9217 | 0xA217 => SENSING,
        0xA001 => COLOR_SPACE,
        0xA300 => FILE_SOURCE,
        0xA401 => CUSTOM_RENDERED,
        0xA402 => EXPOSURE_MODE,
        0xA403 => WHITE_BALANCE,
        0xA406 => SCENE_CAPTURE,
        0xA407 => GAIN,
        0xA408 | 0xA409 => CONTRAST,
        0xA40A => SHARPNESS,
        0xA40C => DISTANCE_RANGE,
        0xA460 => COMPOSITE,
        _ => return None,
    };
    Some(enum_name(table, v))
}

fn interpret(kind: Kind, e: &Entry, ifd: &Ifd, aux: &Aux) -> Option<String> {
    let t = e.tag;
    match kind {
        Kind::Gps => return gps_value(e, ifd),
        Kind::Interop => {
            return match t {
                1 => Some(e.text()),
                2 => version_text(e),
                _ => None,
            };
        }
        Kind::Tiff | Kind::Exif => {}
        Kind::Maker(m) => {
            if name_of(kind, t).is_some_and(|n| n.contains("Version")) {
                return version_text(e);
            }
            // A maker's numbers that stand for a setting are put in words where the setting is publicly documented.
            return if matches!(e.typ, 1 | 3 | 4 | 6 | 8 | 9) { makernote::value_name(m.name, t, &e.ints()) } else { None };
        }
        Kind::Sub(_) => {
            return if name_of(kind, t).is_some_and(|n| n.contains("Version")) { version_text(e) } else { None };
        }
    }
    let f = e.floats();
    let f0 = f.first().copied();
    if matches!(t, 0x152) {
        return Some(e.ints().iter().map(|&v| enum_name(EXTRA_SAMPLES, v)).collect::<Vec<_>>().join(", "));
    }
    if let (Some(v), true) = (e.first(), e.ints().len() == 1)
        && let Some(s) = simple_enum(t, v)
    {
        return Some(s);
    }
    match t {
        0x132 | 0x9003 | 0x9004 | 0xC71B => {
            let mut s = date_text(&e.text());
            if let Some(sub) = aux.subsec.get(&t) {
                s.push('.');
                s.push_str(sub);
            }
            if let Some(off) = aux.offset.get(&t) {
                s.push(' ');
                s.push_str(off);
            }
            Some(s)
        }
        0x9C9B..=0x9C9F => Some(utf16(&e.data, true).trim_matches('\0').to_string()),
        0x829A => f0.map(exposure_time),
        0x829D | 0xA20D => f0.map(fnumber),
        0x9202 | 0x9205 => f0.map(|v| fnumber(2f64.powf(v / 2.0))),
        0x9201 => f0.map(|v| exposure_time(2f64.powf(-v))),
        0x9203 => f0.map(|v| format!("{} EV", num(v))),
        0x9204 => f0.map(|v| format!("{}{} EV", if v > 0.0 { "+" } else { "" }, num(v))),
        0x9206 => f0.map(|v| if v == 0.0 { tr("Unknown").to_string() } else if v >= 4294967295.0 { tr("Infinity").to_string() } else { format!("{} m", num(v)) }),
        0x920A => f0.map(|v| format!("{} mm", num(v))),
        0xA405 => f0.map(|v| format!("{} mm", num(v))),
        0xA404 => f0.map(|v| if v == 0.0 { tr("Digital zoom not used").to_string() } else { format!("{}×", num(v)) }),
        0x8827 | 0x8832 | 0x8833 => Some(e.ints().iter().map(|v| v.to_string()).collect::<Vec<_>>().join(", ")),
        0x9209 => e.first().map(flash_text),
        0x9000 | 0xA000 => version_text(e).or_else(|| Some(text_of(&e.data))),
        0xC612 | 0xC613 => Some(e.ints().iter().map(|v| v.to_string()).collect::<Vec<_>>().join(".")),
        0x9101 => Some(
            e.data
                .iter()
                .map(|&b| match b {
                    0 => "-",
                    1 => "Y",
                    2 => "Cb",
                    3 => "Cr",
                    4 => "R",
                    5 => "G",
                    6 => "B",
                    _ => "?",
                })
                .collect::<Vec<_>>()
                .join(" "),
        ),
        0x9286 => Some(user_comment(e)),
        0xA301 => e.data.first().map(|&b| if b == 1 { tr("Directly photographed").to_string() } else { tf!("Unknown ({b})") }),
        0xA300 => e.data.first().map(|&b| enum_name(FILE_SOURCE, b as i64)),
        0x828E | 0xA302 => cfa(e),
        0x212 => {
            let v = e.ints();
            match v.as_slice() {
                [2, 2] => Some("YCbCr4:2:0 (2 2)".into()),
                [2, 1] => Some("YCbCr4:2:2 (2 1)".into()),
                [1, 1] => Some("YCbCr4:4:4 (1 1)".into()),
                [4, 1] => Some("YCbCr4:1:1 (4 1)".into()),
                _ => None,
            }
        }
        0x9214 | 0xA214 => {
            let v = e.ints();
            match v.as_slice() {
                [x, y] => Some(tf!("Point at {x}, {y}")),
                [x, y, d] => Some(tf!("Circle centred at {x}, {y}, diameter {d}")),
                [x, y, w, h] => Some(tf!("Rectangle centred at {x}, {y}, {w} wide, {h} high")),
                _ => None,
            }
        }
        0xA432 | 0xC630 => {
            if f.len() == 4 && f.iter().all(|v| v.is_finite()) {
                let (a, b) = (num(f[0]), num(f[1]));
                let fa = if f[2] > 0.0 { fnumber(f[2]) } else { "?".into() };
                let fb = if f[3] > 0.0 { fnumber(f[3]) } else { "?".into() };
                Some(if f[0] == f[1] { format!("{a} mm, {fa}") } else { format!("{a}–{b} mm, {fa}–{fb}") })
            } else {
                None
            }
        }
        0x11A | 0x11B | 0xA20E | 0xA20F | 0x920E | 0x920F => f0.map(num),
        0x8298 => {
            let t = e.text();
            Some(t)
        }
        0x9010..=0x9012 | 0x9290..=0x9292 | 0xA420 | 0xA430..=0xA431 | 0xA433..=0xA43C | 0x10E | 0x10F | 0x110 | 0x131 | 0x13B | 0x13C => {
            if e.typ == 2 { Some(e.text()) } else { None }
        }
        0x2BC => Some(tf!("{n} bytes of XMP", n = e.data.len())),
        0x83BB => Some(tf!("{n} bytes of IPTC-IIM", n = e.data.len())),
        0x8649 => Some(tf!("{n} bytes of Photoshop resources", n = e.data.len())),
        0x8773 => Some(tf!("{n} bytes of ICC profile", n = e.data.len())),
        0x14A => Some(tf!("{n} SubIFDs", n = e.ints().len())),
        0x8769 | 0x8825 | 0xA005 => e.first().map(|o| tf!("IFD at offset {o}")),
        0x927C => Some(tf!("{n} bytes (maker note, see its own section)", n = e.data.len())),
        0x4746 => e.first().map(|v| tf!("{v} of 5 stars")),
        0x9400..=0x9405 => f0.map(num),
        0xA500 => f0.map(num),
        _ => None,
    }
}

fn cfa(e: &Entry) -> Option<String> {
    let d = &e.data;
    if d.len() < 4 {
        return None;
    }
    let (cols, rows) = (u16_of(&d[0..2], e.le) as usize, u16_of(&d[2..4], e.le) as usize);
    if cols == 0 || rows == 0 || d.len() < 4 + cols * rows || cols > 16 || rows > 16 {
        return None;
    }
    let mut s = String::new();
    for r in 0..rows {
        s.push('[');
        let row: Vec<&str> = (0..cols).map(|c| CFA_COLOURS.get(d[4 + r * cols + c] as usize).copied().unwrap_or("?")).collect();
        s.push_str(&row.join(", "));
        s.push(']');
    }
    Some(s)
}

/// The value as numbers or text, plain.
fn plain(e: &Entry) -> String {
    if let Some(p) = &e.problem {
        return format!("({p})");
    }
    match e.typ {
        2 => clip(&e.text(), 600),
        7 | 1 if e.typ == 7 || e.count > 64 => {
            let printable = e.data.len() >= 4 && e.data.iter().all(|&b| (0x20..0x7F).contains(&b) || b == 0 || b == b'\n');
            if printable { clip(text_of(&e.data).trim_matches('\0'), 300) } else { tf!("{n} bytes: {h}", n = e.data.len(), h = hex(&e.data, 16)) }
        }
        5 | 10 | 11 | 12 => {
            let f = e.floats();
            let mut s: Vec<String> = f.iter().take(32).map(|&v| num(v)).collect();
            if f.len() > 32 {
                s.push(tf!("… ({n} values)", n = f.len()));
            }
            s.join(", ")
        }
        _ => {
            let v = e.ints();
            let mut s: Vec<String> = v.iter().take(32).map(|x| x.to_string()).collect();
            if v.len() > 32 {
                s.push(tf!("… ({n} values)", n = v.len()));
            }
            s.join(", ")
        }
    }
}

fn raw(e: &Entry) -> String {
    if e.problem.is_some() {
        return String::new();
    }
    match e.typ {
        2 => format!("\"{}\"", clip(&text_of(&e.data).trim_end_matches('\0').replace('\0', "\\0"), 200)),
        1 | 7 | 6 if e.data.len() > 1 => hex(&e.data, 24),
        5 | 10 => {
            let r = e.rats();
            let mut s: Vec<String> = r.iter().take(12).map(|(n, d)| format!("{n}/{d}")).collect();
            if r.len() > 12 {
                s.push("…".into());
            }
            s.join(" ")
        }
        11 | 12 => plain(e),
        _ => {
            let v = e.ints();
            let mut s: Vec<String> = v.iter().take(16).map(|x| x.to_string()).collect();
            if v.len() > 16 {
                s.push("…".into());
            }
            s.join(" ")
        }
    }
}

fn ifd_table(ifd: &Ifd, aux: &Aux, label: &str) -> Table {
    let mut t = table(&ifd.title, &["Tag", "Name", "Type", "Count", "Value", "Raw"]);
    if !label.is_empty() {
        t.title = format!("{} ({label})", ifd.title);
    }
    for e in &ifd.entries {
        let name = name_of(ifd.kind, e.tag).map(|s| s.to_string()).unwrap_or_else(|| tr("Unknown").to_string());
        let value = match &e.problem {
            Some(p) => format!("({p})"),
            None => interpret(ifd.kind, e, ifd, aux).filter(|s| !s.is_empty()).unwrap_or_else(|| plain(e)),
        };
        t.rows.push(vec![format!("0x{:04X}", e.tag), name, type_name(e.typ), e.count.to_string(), clip(&value, 700), raw(e)]);
    }
    t
}

/// Reads one EXIF block into `out`, returning what its IFD0 carries inside.
pub fn read(data: &[u8], label: &str, tiff_file: bool, out: &mut Out) -> Option<Vec<Inner>> {
    let (le, magic_ok) = match data.get(0..2) {
        Some(b"II") => (true, true),
        Some(b"MM") => (false, true),
        _ => (true, false),
    };
    let magic = if magic_ok && data.len() >= 8 { u16_of(&data[2..4], le) } else { 0 };
    let sec_title = if label.is_empty() { tr("EXIF / TIFF").to_string() } else { format!("{} ({label})", tr("EXIF / TIFF")) };
    if !magic_ok || data.len() < 8 {
        out.section(Section {
            title: sec_title,
            rows: vec![(tr("Problem").to_string(), tf!("Not TIFF data (it should start with II or MM); {n} bytes not read", n = data.len()))],
            tables: Vec::new(),
        });
        return None;
    }
    let big = magic == 43;
    if big && (data.len() < 16 || u16_of(&data[4..6], le) != 8 || u16_of(&data[6..8], le) != 0) {
        out.section(Section {
            title: sec_title,
            rows: vec![(tr("Problem").to_string(), tr("A BigTIFF header that isn't well formed (it should give 8-byte offsets); not read").to_string())],
            tables: Vec::new(),
        });
        return None;
    }
    let rd = Rd { d: data, le, big };
    let mut w = Walk { d: data, makers: Vec::new(), notes: Vec::new(), seen: HashSet::new(), embedded: Vec::new(), make: String::new(), total: 0 };
    // The Make is needed before maker notes are read: find it in IFD0 first.
    let ifd0 = if big { rd.u64(8).and_then(|o| usize::try_from(o).ok()).unwrap_or(16) } else { rd.u32(4).unwrap_or(8) as usize };
    let (count_size, entry_size, word) = rd.sizes();
    if let Some(n) = rd.entry_count(ifd0) {
        for i in 0..n.min(data.len().saturating_sub(ifd0 + count_size) / entry_size) {
            let e = ifd0 + count_size + i * entry_size;
            if rd.u16(e) == Some(0x10F)
                && let (Some(c), Some(o)) = (rd.word(e + 4), rd.word(e + 4 + word))
            {
                let c = usize::try_from(c).unwrap_or(usize::MAX);
                let bytes = if c <= word { data.get(e + 4 + word..(e + 4 + word).saturating_add(c)) } else { usize::try_from(o).ok().and_then(|o| data.get(o..o.saturating_add(c))) };
                if let Some(b) = bytes {
                    w.make = text_of(b).trim_matches('\0').trim().to_string();
                }
            }
        }
    }
    let mut ifds: Vec<Ifd> = Vec::new();
    w.ifd(rd, 0, ifd0, Kind::Tiff, tr("IFD0 (main image)").to_string(), Some(0), 0, &mut ifds);
    if ifds.is_empty() {
        out.section(Section {
            title: sec_title,
            rows: vec![(tr("Problem").to_string(), tf!("IFD0 at offset {ifd0} can't be read")), (tr("Notes").to_string(), w.notes.join("; "))],
            tables: Vec::new(),
        });
        return None;
    }
    if tiff_file && let Some(second) = ifds.iter_mut().find(|i| i.title == "IFD1") {
        second.title = tr("IFD1 (next image)").to_string();
    }
    for i in ifds.iter_mut() {
        if i.title == "IFD1" {
            i.title = tr("IFD1 (thumbnail)").to_string();
        }
    }

    // What the date tags can borrow from their neighbours.
    let mut aux = Aux { offset: HashMap::new(), subsec: HashMap::new() };
    for i in &ifds {
        if !matches!(i.kind, Kind::Tiff | Kind::Exif) {
            continue;
        }
        for e in &i.entries {
            let target = match e.tag {
                0x9010 | 0x9290 => 0x132,
                0x9011 | 0x9291 => 0x9003,
                0x9012 | 0x9292 => 0x9004,
                _ => continue,
            };
            if e.problem.is_some() {
                continue;
            }
            let t = e.text();
            if t.is_empty() {
                continue;
            }
            if e.tag >= 0x9290 { aux.subsec.entry(target).or_insert(t) } else { aux.offset.entry(target).or_insert(t) };
        }
    }

    // Facts, location, orientation, evidence.
    facts(&ifds, &aux, out);
    let gps = ifds.iter().find(|i| matches!(i.kind, Kind::Gps));
    let mut gps_rows = Vec::new();
    if let Some(g) = gps
        && let Some(loc) = location(g)
    {
        gps_rows = gps_section_rows(g, loc);
        if out.tags.location.is_none() {
            out.tags.location = Some(loc);
        }
    }
    for (label, bytes) in w.embedded.drain(..) {
        out.embed(label, bytes);
    }

    // The blocks IFD0 carries.
    let mut inner = Vec::new();
    if let Some(i0) = ifds.first() {
        if let Some(e) = i0.get(0x2BC) {
            inner.push(Inner::Xmp(text_of(&e.data).trim_matches('\0').to_string()));
        }
        if let Some(e) = i0.get(0x83BB) {
            inner.push(Inner::Iptc(e.data.clone()));
        }
        if let Some(e) = i0.get(0x8649) {
            inner.push(Inner::Photoshop(e.data.clone()));
        }
        if let Some(e) = i0.get(0x8773) {
            inner.push(Inner::Icc(e.data.clone()));
        }
    }

    // The EXIF section.
    let mut rows = vec![
        (tr("Byte order").to_string(), if le { tr("Little-endian (II, Intel)").to_string() } else { tr("Big-endian (MM, Motorola)").to_string() }),
        (tr("Kind of TIFF").to_string(), if big { tr("BigTIFF (8-byte offsets, for files over 4 GB)").to_string() } else { tr("TIFF").to_string() }),
        (tr("Size").to_string(), tf!("{n} bytes", n = data.len())),
        (tr("IFDs read").to_string(), ifds.iter().map(|i| i.title.clone()).collect::<Vec<_>>().join(", ")),
    ];
    if magic != 42 && !big {
        rows.push((tr("Header").to_string(), tf!("Magic number {magic} (a raw file's variant of TIFF); read as TIFF")));
    }
    for i in &ifds {
        for n in &i.notes {
            rows.push((tr("Note").to_string(), format!("{}: {n}", i.title)));
        }
        for e in &i.entries {
            if let Some(p) = &e.problem {
                rows.push((tr("Problem").to_string(), format!("{} 0x{:04X} {}: {p}", i.title, e.tag, name_of(i.kind, e.tag).unwrap_or(""))));
            }
        }
    }
    for n in &w.notes {
        rows.push((tr("Note").to_string(), n.clone()));
    }
    let tables: Vec<Table> = ifds.iter().filter(|i| !matches!(i.kind, Kind::Maker(_))).map(|i| ifd_table(i, &aux, "")).collect();
    out.section(Section { title: sec_title, rows, tables });
    if !gps_rows.is_empty() {
        out.section(Section { title: tr("GPS").to_string(), rows: gps_rows, tables: Vec::new() });
    }

    // Maker notes.
    for mn in &w.makers {
        let mut rows = vec![
            (tr("Maker").to_string(), mn.name.clone()),
            (tr("Format").to_string(), mn.how.clone()),
            (tr("Size").to_string(), tf!("{n} bytes", n = mn.size)),
            (
                tr("Tag names").to_string(),
                if mn.named { tr("named (the publicly documented tags; others by number)").to_string() } else { tr("not named: listed by tag number with raw values").to_string() },
            ),
        ];
        for n in &mn.notes {
            rows.push((tr("Note").to_string(), n.clone()));
        }
        let mut tables = Vec::new();
        for i in &mn.ifds {
            for n in &i.notes {
                rows.push((tr("Note").to_string(), format!("{}: {n}", i.title)));
            }
            tables.push(ifd_table(i, &aux, ""));
            if let Kind::Maker(m) = i.kind {
                // What a camera scrambles: Nikon's ShotInfo and lens data, Sony's enciphered blocks.
                let model = ifds.first().and_then(|i0| i0.get(0x110)).map(Entry::text).unwrap_or_default();
                let (decoded, said) = super::makernote_decode::tables(m.name, i, &model);
                tables.extend(decoded);
                for n in said {
                    rows.push((tr("Note").to_string(), n));
                }
            }
            if let (Kind::Maker(m), true) = (i.kind, mn.maker.is_some()) {
                for arr in m.arrays {
                    if let Some(e) = i.get(arr.tag) {
                        let mut t = table(arr.title, &["Index", "Name", "Value"]);
                        for (k, v) in e.ints().iter().enumerate() {
                            let name = arr.names.iter().find(|(n, _)| *n as usize == k).map(|(_, n)| n.to_string()).unwrap_or_default();
                            let shown = match makernote::array_value_name(m.name, arr.tag, k, *v) {
                                Some(words) => format!("{v} ({words})"),
                                None => v.to_string(),
                            };
                            t.rows.push(vec![k.to_string(), name, shown]);
                        }
                        tables.push(t);
                    }
                }
            }
            // A JPEG preview kept in the note.
            for e in &i.entries {
                if e.data.len() > 300 && e.data.starts_with(&[0xFF, 0xD8, 0xFF]) {
                    let n = name_of(i.kind, e.tag).unwrap_or("tag");
                    out.embed(tf!("{maker} maker note: {n}", maker = mn.name), e.data.clone());
                }
            }
        }
        out.section(Section { title: tf!("Maker notes: {name}", name = mn.name), rows, tables });
    }
    Some(inner)
}

fn facts(ifds: &[Ifd], aux: &Aux, out: &mut Out) {
    let find = |tag: u16| -> Option<&Entry> {
        ifds.iter().filter(|i| matches!(i.kind, Kind::Tiff | Kind::Exif)).find_map(|i| i.get(tag))
    };
    let text = |tag: u16| find(tag).filter(|e| e.typ == 2 || e.typ == 7).map(|e| e.text()).filter(|s| !s.is_empty());
    let i0 = &ifds[0];
    let f = &mut out.facts;
    if let Some(s) = text(0x10F) {
        super::Facts::fill(&mut f.make, s);
    }
    if let Some(s) = text(0x110) {
        super::Facts::fill(&mut f.model, s);
    }
    let lens = text(0xA434).or_else(|| find(0xA432).and_then(|e| interpret(Kind::Exif, e, i0, aux)));
    if let Some(l) = lens {
        let l = match text(0xA433) {
            Some(mk) if !l.to_lowercase().starts_with(&mk.to_lowercase()) && !l.contains("mm") => format!("{mk} {l}"),
            _ => l,
        };
        super::Facts::fill(&mut f.lens, l);
    }
    if let Some(e) = find(0x9003).or_else(|| find(0x9004)).or_else(|| find(0x132))
        && let Some(s) = interpret(Kind::Exif, e, i0, aux)
    {
        super::Facts::fill(&mut f.taken, s);
    }
    let mut parts = Vec::new();
    if let Some(v) = find(0x829A).and_then(|e| e.floats().first().copied()) {
        parts.push(exposure_time(v));
    }
    if let Some(v) = find(0x829D).and_then(|e| e.floats().first().copied()) {
        parts.push(fnumber(v));
    }
    if let Some(v) = find(0x8827).or_else(|| find(0x8832)).and_then(|e| e.first()) {
        parts.push(tf!("ISO {v}"));
    }
    if let Some(v) = find(0x920A).and_then(|e| e.floats().first().copied()).filter(|v| v.is_finite()) {
        let mm = num(v);
        match find(0xA405).and_then(|e| e.first()).filter(|&v| v > 0) {
            Some(eq) => parts.push(tf!("{mm} mm ({eq} mm equivalent)")),
            None => parts.push(tf!("{mm} mm")),
        }
    }
    if !parts.is_empty() {
        super::Facts::fill(&mut f.exposure, parts.join(", "));
    }
    if let Some(s) = text(0x131) {
        super::Facts::fill(&mut f.software, s);
    }
    if let Some(s) = text(0x13B).or_else(|| text(0xA437)) {
        super::Facts::fill(&mut f.author, s);
    }
    if let Some(s) = text(0x8298) {
        super::Facts::fill(&mut f.copyright, s);
    }
    if out.tags.orientation.is_none()
        && let Some(v) = i0.get(0x112).and_then(|e| e.first()).filter(|v| (1..=8).contains(v))
    {
        out.tags.orientation = Some(v as u16);
    }
    // AI evidence in EXIF's own text.
    for (tag, key) in [(0x131, "Software"), (0x10E, "ImageDescription"), (0x9286, "UserComment"), (0xA43B, "ImageEditingSoftware"), (0xA43A, "RAWDevelopingSoftware"), (0xA43C, "MetadataEditingSoftware"), (0x13B, "Artist"), (0x10F, "Make"), (0xC716, "PreviewApplicationName")] {
        if let Some(e) = find(tag) {
            let t = if tag == 0x9286 { user_comment(e) } else { e.text() };
            if t.is_empty() {
                continue;
            }
            let t = if t.starts_with('[') && tag == 0x9286 { t.split_once("] ").map(|x| x.1.to_string()).unwrap_or(t) } else { t };
            let k = if matches!(key, "Software" | "ImageEditingSoftware" | "RAWDevelopingSoftware" | "MetadataEditingSoftware" | "PreviewApplicationName") { "Software" } else { key };
            super::ai::from_text("EXIF", k, &t, &mut out.evidence);
            if k == "Software" && key != "Software" {
                // already handled as a generator name
            }
        }
    }
    let _ = AiKind::Edited;
}

/// Decimal degrees from the GPS IFD.
fn location(g: &Ifd) -> Option<(f64, f64, Option<f64>)> {
    let lat = dms(g.get(2)?)?;
    let lon = dms(g.get(4)?)?;
    let lat = if g.get(1).map(|r| r.text()).as_deref() == Some("S") { -lat } else { lat };
    let lon = if g.get(3).map(|r| r.text()).as_deref() == Some("W") { -lon } else { lon };
    if lat.abs() > 90.0 || lon.abs() > 180.0 || (lat == 0.0 && lon == 0.0 && g.get(2).and_then(|e| e.floats().first().copied()) == Some(0.0)) {
        return None;
    }
    let alt = g.get(6).and_then(|e| e.floats().first().copied()).filter(|v| v.is_finite()).map(|a| if g.get(5).and_then(|r| r.first()) == Some(1) { -a } else { a });
    Some((lat, lon, alt))
}

fn gps_section_rows(g: &Ifd, loc: (f64, f64, Option<f64>)) -> Vec<(String, String)> {
    let mut rows = vec![
        (tr("Latitude").to_string(), format!("{:.6}°", loc.0)),
        (tr("Longitude").to_string(), format!("{:.6}°", loc.1)),
    ];
    if let Some(a) = loc.2 {
        rows.push((tr("Altitude").to_string(), format!("{} m", num(a))));
    }
    let dummy = Aux { offset: HashMap::new(), subsec: HashMap::new() };
    for (tag, key) in [(0x7, "Time (UTC)"), (0x1D, "Date"), (0xD, "Speed"), (0x11, "Image direction"), (0xF, "Track"), (0x12, "Map datum"), (0x1B, "Processing method"), (0x1F, "Position error")] {
        if let Some(e) = g.get(tag)
            && let Some(s) = interpret(Kind::Gps, e, g, &dummy).or_else(|| Some(e.text())).filter(|s| !s.is_empty())
        {
            rows.push((tr(key).to_string(), s));
        }
    }
    rows
}
