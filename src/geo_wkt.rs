//! WKT (well-known text) and WKB in hexadecimal, both ways for WKT (reading only for WKB). Points, lines, polygons,
//! the Multi versions and collections, with Z, M or ZM (M is dropped), EMPTY, and EWKT's `SRID=4326;` in front.

use crate::geo_formats::{Feat, G, Imported, P, num};
use crate::i18n::{tf, tr};

const TYPES: [&str; 7] = ["POINT", "LINESTRING", "POLYGON", "MULTIPOINT", "MULTILINESTRING", "MULTIPOLYGON", "GEOMETRYCOLLECTION"];

struct Lex<'a> {
    s: &'a [u8],
    i: usize,
}

impl Lex<'_> {
    fn ws(&mut self) {
        while self.s.get(self.i).is_some_and(|c| c.is_ascii_whitespace()) {
            self.i += 1;
        }
    }
    fn eat(&mut self, c: u8) -> bool {
        self.ws();
        if self.s.get(self.i) == Some(&c) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn word(&mut self) -> String {
        self.ws();
        let start = self.i;
        while self.s.get(self.i).is_some_and(u8::is_ascii_alphabetic) {
            self.i += 1;
        }
        String::from_utf8_lossy(&self.s[start..self.i]).to_uppercase()
    }
    fn number(&mut self) -> Option<f64> {
        self.ws();
        let start = self.i;
        while self.s.get(self.i).is_some_and(|c| c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.' | b'e' | b'E')) {
            self.i += 1;
        }
        std::str::from_utf8(&self.s[start..self.i]).ok()?.parse().ok()
    }
    /// One position, its numbers read according to the dimension word.
    fn pos(&mut self, dim: &str) -> Option<P> {
        let mut n = Vec::new();
        while let Some(v) = self.number() {
            n.push(v);
            if n.len() == 4 {
                break;
            }
        }
        if n.len() < 2 {
            return None;
        }
        let z = if dim == "M" { None } else { n.get(2).copied() };
        Some(P::xyz(n[0], n[1], z))
    }
    fn list(&mut self, dim: &str) -> Option<Vec<P>> {
        if !self.eat(b'(') {
            return None;
        }
        let mut out = Vec::new();
        loop {
            // MULTIPOINT may write each point in its own brackets.
            let bracket = self.eat(b'(');
            out.push(self.pos(dim)?);
            if bracket && !self.eat(b')') {
                return None;
            }
            if !self.eat(b',') {
                break;
            }
        }
        self.eat(b')').then_some(out)
    }
    fn rings(&mut self, dim: &str) -> Option<Vec<Vec<P>>> {
        if !self.eat(b'(') {
            return None;
        }
        let mut out = vec![self.list(dim)?];
        while self.eat(b',') {
            out.push(self.list(dim)?);
        }
        self.eat(b')').then_some(out)
    }
    fn polys(&mut self, dim: &str) -> Option<Vec<Vec<Vec<P>>>> {
        if !self.eat(b'(') {
            return None;
        }
        let mut out = vec![self.rings(dim)?];
        while self.eat(b',') {
            out.push(self.rings(dim)?);
        }
        self.eat(b')').then_some(out)
    }

    fn geometry(&mut self, depth: usize) -> Option<G> {
        if depth > 8 {
            return None;
        }
        self.ws();
        // EWKT's SRID prefix.
        if self.s[self.i..].len() > 5 && self.s[self.i..self.i + 5].eq_ignore_ascii_case(b"SRID=") {
            while self.s.get(self.i).is_some_and(|c| *c != b';') {
                self.i += 1;
            }
            self.i += 1;
        }
        let mut name = self.word();
        let mut dim = String::new();
        for suffix in ["ZM", "Z", "M"] {
            if let Some(base) = name.strip_suffix(suffix)
                && TYPES.contains(&base)
            {
                dim = suffix.to_string();
                name = base.to_string();
                break;
            }
        }
        if !TYPES.contains(&name.as_str()) {
            return None;
        }
        let save = self.i;
        let w = self.word();
        if matches!(w.as_str(), "Z" | "M" | "ZM") {
            dim = w;
        } else if w == "EMPTY" {
            return Some(G::Collection(Vec::new()));
        } else {
            self.i = save;
        }
        let dim = dim.as_str();
        Some(match name.as_str() {
            "POINT" => {
                if !self.eat(b'(') {
                    return None;
                }
                let p = self.pos(dim)?;
                if !self.eat(b')') {
                    return None;
                }
                G::Point(p)
            }
            "LINESTRING" => G::Line(self.list(dim)?),
            "POLYGON" => G::Polygon(self.rings(dim)?),
            "MULTIPOINT" => G::MultiPoint(self.list(dim)?),
            "MULTILINESTRING" => G::MultiLine(self.rings(dim)?),
            "MULTIPOLYGON" => G::MultiPolygon(self.polys(dim)?),
            _ => {
                if !self.eat(b'(') {
                    return None;
                }
                let mut parts = vec![self.geometry(depth + 1)?];
                while self.eat(b',') {
                    parts.push(self.geometry(depth + 1)?);
                }
                if !self.eat(b')') {
                    return None;
                }
                G::Collection(parts)
            }
        })
    }
}

/// One geometry from text that is WKT or WKB in hex. None if it isn't, or is EMPTY.
pub fn parse_one(text: &str) -> Option<G> {
    let t = text.trim();
    let g = if is_hex(t) { wkb(&unhex(t)?, &mut 0)? } else { Lex { s: t.as_bytes(), i: 0 }.geometry(0)? };
    (!matches!(&g, G::Collection(c) if c.is_empty())).then_some(g)
}

fn is_hex(t: &str) -> bool {
    t.len() >= 18 && t.len().is_multiple_of(2) && t.bytes().all(|c| c.is_ascii_hexdigit()) && (t.starts_with("00") || t.starts_with("01"))
}

fn unhex(t: &str) -> Option<Vec<u8>> {
    (0..t.len()).step_by(2).map(|i| u8::from_str_radix(&t[i..i + 2], 16).ok()).collect()
}

/// Whether a line of text looks like WKT or WKB (for telling file formats apart).
pub fn looks_like(first: &str) -> bool {
    let t = first.trim();
    let t = t.strip_prefix("SRID=").and_then(|r| r.split_once(';')).map_or(t, |(_, r)| r.trim_start());
    let up = t.to_uppercase();
    is_hex(t) || TYPES.iter().any(|ty| up.strip_prefix(ty).is_some_and(|rest| rest.trim_start().starts_with(['(', 'Z', 'M', 'E']) || rest.is_empty()))
}

fn wkb(b: &[u8], at: &mut usize) -> Option<G> {
    let le = *b.get(*at)? == 1;
    *at += 1;
    let u32_at = |at: &mut usize| -> Option<u32> {
        let a: [u8; 4] = b.get(*at..*at + 4)?.try_into().ok()?;
        *at += 4;
        Some(if le { u32::from_le_bytes(a) } else { u32::from_be_bytes(a) })
    };
    let kind = u32_at(at)?;
    let (mut z, mut m) = (kind & 0x8000_0000 != 0, kind & 0x4000_0000 != 0);
    let has_srid = kind & 0x2000_0000 != 0;
    let mut base = kind & 0x0FFF_FFFF;
    if base >= 1000 {
        match base / 1000 {
            1 => z = true,
            2 => m = true,
            3 => (z, m) = (true, true),
            _ => return None,
        }
        base %= 1000;
    }
    if has_srid {
        u32_at(at)?;
    }
    let f64_at = |at: &mut usize| -> Option<f64> {
        let a: [u8; 8] = b.get(*at..*at + 8)?.try_into().ok()?;
        *at += 8;
        Some(if le { f64::from_le_bytes(a) } else { f64::from_be_bytes(a) })
    };
    let pos = |at: &mut usize| -> Option<P> {
        let (x, y) = (f64_at(at)?, f64_at(at)?);
        let zv = if z { Some(f64_at(at)?) } else { None };
        if m {
            f64_at(at)?;
        }
        Some(P::xyz(x, y, zv))
    };
    let count = |at: &mut usize| -> Option<usize> { u32_at(at).map(|n| n as usize).filter(|n| *n < 10_000_000) };
    let line = |at: &mut usize| -> Option<Vec<P>> { (0..count(at)?).map(|_| pos(at)).collect() };
    let rings = |at: &mut usize| -> Option<Vec<Vec<P>>> { (0..count(at)?).map(|_| line(at)).collect() };
    Some(match base {
        1 => G::Point(pos(at)?),
        2 => G::Line(line(at)?),
        3 => G::Polygon(rings(at)?),
        4..=7 => {
            let n = count(at)?;
            let parts: Vec<G> = (0..n).map(|_| wkb(b, at)).collect::<Option<_>>()?;
            match base {
                4 => G::MultiPoint(parts.iter().filter_map(|g| if let G::Point(p) = g { Some(*p) } else { None }).collect()),
                5 => G::MultiLine(parts.into_iter().filter_map(|g| if let G::Line(l) = g { Some(l) } else { None }).collect()),
                6 => G::MultiPolygon(parts.into_iter().filter_map(|g| if let G::Polygon(l) = g { Some(l) } else { None }).collect()),
                _ => G::Collection(parts),
            }
        }
        _ => return None,
    })
}

/// Every geometry in some text, one after another (WKT, or WKB in hex one to a line).
pub fn read(text: &str, _bytes: &[u8]) -> Result<Imported, String> {
    let mut feats = Vec::new();
    let t = text.trim_start_matches('\u{FEFF}');
    let mut lex = Lex { s: t.as_bytes(), i: 0 };
    loop {
        while lex.s.get(lex.i).is_some_and(|c| c.is_ascii_whitespace() || *c == b';' || *c == b',') {
            lex.i += 1;
        }
        if lex.i >= lex.s.len() {
            break;
        }
        // A hex line is WKB.
        let rest = &t[lex.i..];
        let line = rest.lines().next().unwrap_or("").trim();
        let g = if is_hex(line) {
            lex.i += rest.find(line).unwrap_or(0) + line.len();
            unhex(line).and_then(|b| wkb(&b, &mut 0))
        } else {
            lex.geometry(0)
        };
        let Some(g) = g else {
            let line_no = t[..lex.i.min(t.len())].matches('\n').count() + 1;
            if feats.is_empty() {
                return Err(tf!("No WKT geometry could be read (stopped at line {line_no})."));
            }
            return Ok(Imported { notes: vec![tf!("Reading stopped at line {line_no}, which isn't WKT.")], feats, ..Default::default() });
        };
        if !matches!(&g, G::Collection(c) if c.is_empty()) {
            feats.push(Feat::new(g));
        }
    }
    if feats.is_empty() {
        return Err(tr("There is no geometry in that text.").to_string());
    }
    Ok(Imported::of(feats))
}

fn p(p: &P, z: bool) -> String {
    let mut s = format!("{} {}", num(p.x), num(p.y));
    if z {
        s.push_str(&format!(" {}", num(p.z.unwrap_or(0.0))));
    }
    s
}

fn list(l: &[P], z: bool) -> String {
    format!("({})", l.iter().map(|x| p(x, z)).collect::<Vec<_>>().join(", "))
}

fn rings(r: &[Vec<P>], z: bool) -> String {
    format!("({})", r.iter().map(|x| list(x, z)).collect::<Vec<_>>().join(", "))
}

/// WKT for a geometry, with Z if any position has an altitude.
pub fn write(g: &G) -> String {
    let z = g.positions().iter().any(|x| x.z.is_some());
    let tag = |name: &str| if z { format!("{name} Z ") } else { format!("{name} ") };
    match g {
        G::Point(x) => format!("{}({})", tag("POINT"), p(x, z)),
        G::MultiPoint(l) if l.is_empty() => "MULTIPOINT EMPTY".into(),
        G::MultiPoint(l) => format!("{}({})", tag("MULTIPOINT"), l.iter().map(|x| format!("({})", p(x, z))).collect::<Vec<_>>().join(", ")),
        G::Line(l) => format!("{}{}", tag("LINESTRING"), list(l, z)),
        G::MultiLine(r) => format!("{}{}", tag("MULTILINESTRING"), rings(r, z)),
        G::Polygon(r) => format!("{}{}", tag("POLYGON"), rings(r, z)),
        G::MultiPolygon(m) => format!("{}({})", tag("MULTIPOLYGON"), m.iter().map(|r| rings(r, z)).collect::<Vec<_>>().join(", ")),
        G::Collection(c) if c.is_empty() => "GEOMETRYCOLLECTION EMPTY".into(),
        G::Collection(c) => format!("GEOMETRYCOLLECTION ({})", c.iter().map(write).collect::<Vec<_>>().join(", ")),
    }
}

/// One geometry to a line, features with none left out.
pub fn write_all(feats: &[Feat]) -> (String, Vec<String>) {
    let mut s = String::new();
    let mut none = 0;
    for f in feats {
        match &f.geom {
            Some(g) => {
                s.push_str(&write(g));
                s.push('\n');
            }
            None => none += 1,
        }
    }
    let notes = if none > 0 { vec![tf!("{none} features with no geometry were left out.")] } else { vec![tr("WKT has no properties; they were left out.").to_string()] };
    (s, notes)
}
