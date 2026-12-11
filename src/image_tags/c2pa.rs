//! C2PA content credentials in JUMBF: the box structure, the manifests, claims, assertions by label, and who signed
//! (from the signature's certificate). The signature and the certificate chain are checked (see `c2pa_verify`); the
//! picture's own hashes are not, and nothing is checked against a list of authorities to trust.

use super::{Out, clip, hex, table, text_of};
use crate::i18n::{tf, tr};
use crate::image_meta::{AiKind, Section, Table};

// ---- a value from CBOR or JSON ----

#[derive(Clone, Debug)]
pub enum V {
    Null,
    Bool(bool),
    Int(i128),
    Float(f64),
    Text(String),
    Bytes(Vec<u8>),
    Arr(Vec<V>),
    Map(Vec<(V, V)>),
    Tag(u64, Box<V>),
}

impl V {
    pub fn get(&self, key: &str) -> Option<&V> {
        match self {
            V::Map(m) => m.iter().find(|(k, _)| matches!(k, V::Text(t) if t == key)).map(|(_, v)| v),
            V::Tag(_, inner) => inner.get(key),
            _ => None,
        }
    }
    pub fn text(&self) -> Option<&str> {
        match self {
            V::Text(t) => Some(t),
            _ => None,
        }
    }
    pub fn show(&self, max: usize) -> String {
        let mut s = String::new();
        self.write(&mut s, max + 8, 0);
        clip(&s, max)
    }
    fn write(&self, s: &mut String, max: usize, depth: usize) {
        if s.len() > max || depth > 12 {
            return;
        }
        match self {
            V::Null => s.push_str("null"),
            V::Bool(b) => s.push_str(&b.to_string()),
            V::Int(i) => s.push_str(&i.to_string()),
            V::Float(f) => s.push_str(&super::num(*f)),
            V::Text(t) => {
                s.push('"');
                s.push_str(t);
                s.push('"');
            }
            V::Bytes(b) => s.push_str(&format!("h'{}' ({} bytes)", hex(b, 12).replace(' ', ""), b.len())),
            V::Arr(a) => {
                s.push('[');
                for (i, v) in a.iter().enumerate() {
                    if i > 0 {
                        s.push_str(", ");
                    }
                    v.write(s, max, depth + 1);
                }
                s.push(']');
            }
            V::Map(m) => {
                s.push('{');
                for (i, (k, v)) in m.iter().enumerate() {
                    if i > 0 {
                        s.push_str(", ");
                    }
                    match k {
                        V::Text(t) => s.push_str(t),
                        o => o.write(s, max, depth + 1),
                    }
                    s.push_str(": ");
                    v.write(s, max, depth + 1);
                }
                s.push('}');
            }
            V::Tag(t, v) => {
                s.push_str(&format!("{t}("));
                v.write(s, max, depth + 1);
                s.push(')');
            }
        }
    }
    /// Every (key, value) pair of every map inside, and every text, to scan for what we look for.
    pub fn walk(&self, f: &mut dyn FnMut(Option<&str>, &V)) {
        self.walk_in(None, f, 0);
    }
    fn walk_in(&self, key: Option<&str>, f: &mut dyn FnMut(Option<&str>, &V), depth: usize) {
        if depth > 24 {
            return;
        }
        f(key, self);
        match self {
            V::Arr(a) => a.iter().for_each(|v| v.walk_in(key, f, depth + 1)),
            V::Map(m) => {
                for (k, v) in m {
                    v.walk_in(k.text(), f, depth + 1);
                }
            }
            V::Tag(_, v) => v.walk_in(key, f, depth + 1),
            _ => {}
        }
    }
}

pub fn from_json(v: &serde_json::Value) -> V {
    use serde_json::Value as J;
    match v {
        J::Null => V::Null,
        J::Bool(b) => V::Bool(*b),
        J::Number(n) => n.as_i64().map(|i| V::Int(i as i128)).unwrap_or_else(|| V::Float(n.as_f64().unwrap_or(0.0))),
        J::String(s) => V::Text(s.clone()),
        J::Array(a) => V::Arr(a.iter().map(from_json).collect()),
        J::Object(o) => V::Map(o.iter().map(|(k, v)| (V::Text(k.clone()), from_json(v))).collect()),
    }
}

pub fn cbor(d: &[u8]) -> Option<V> {
    let mut pos = 0;
    let mut budget = 20000;
    item(d, &mut pos, 0, &mut budget)
}

fn arg(d: &[u8], pos: &mut usize, info: u8) -> Option<u64> {
    let n = match info {
        0..=23 => return Some(info as u64),
        24 => 1,
        25 => 2,
        26 => 4,
        27 => 8,
        _ => return None,
    };
    let b = d.get(*pos..*pos + n)?;
    *pos += n;
    Some(b.iter().fold(0u64, |a, &x| (a << 8) | x as u64))
}

fn item(d: &[u8], pos: &mut usize, depth: usize, budget: &mut i32) -> Option<V> {
    *budget -= 1;
    if depth > 32 || *budget < 0 {
        return None;
    }
    let ib = *d.get(*pos)?;
    *pos += 1;
    let (major, info) = (ib >> 5, ib & 0x1F);
    if major == 7 {
        return Some(match info {
            20 => V::Bool(false),
            21 => V::Bool(true),
            22 | 23 => V::Null,
            25 => {
                let b = d.get(*pos..*pos + 2)?;
                *pos += 2;
                let h = u16::from_be_bytes([b[0], b[1]]);
                let (s, e, m) = ((h >> 15) & 1, (h >> 10) & 0x1F, (h & 0x3FF) as f64);
                let v = if e == 0 { m * 2f64.powi(-24) } else if e == 31 { if m == 0.0 { f64::INFINITY } else { f64::NAN } } else { (1.0 + m / 1024.0) * 2f64.powi(e as i32 - 15) };
                V::Float(if s == 1 { -v } else { v })
            }
            26 => {
                let b = d.get(*pos..*pos + 4)?;
                *pos += 4;
                V::Float(f32::from_be_bytes([b[0], b[1], b[2], b[3]]) as f64)
            }
            27 => {
                let b = d.get(*pos..*pos + 8)?;
                *pos += 8;
                V::Float(f64::from_be_bytes(b.try_into().ok()?))
            }
            _ => V::Null,
        });
    }
    if info == 31 {
        // Indefinite length.
        return match major {
            2 | 3 => {
                let mut all = Vec::new();
                loop {
                    if *d.get(*pos)? == 0xFF {
                        *pos += 1;
                        break;
                    }
                    match item(d, pos, depth + 1, budget)? {
                        V::Bytes(b) => all.extend(b),
                        V::Text(t) => all.extend(t.into_bytes()),
                        _ => return None,
                    }
                }
                Some(if major == 2 { V::Bytes(all) } else { V::Text(text_of(&all)) })
            }
            4 => {
                let mut a = Vec::new();
                while *d.get(*pos)? != 0xFF {
                    a.push(item(d, pos, depth + 1, budget)?);
                }
                *pos += 1;
                Some(V::Arr(a))
            }
            5 => {
                let mut m = Vec::new();
                while *d.get(*pos)? != 0xFF {
                    let k = item(d, pos, depth + 1, budget)?;
                    let v = item(d, pos, depth + 1, budget)?;
                    m.push((k, v));
                }
                *pos += 1;
                Some(V::Map(m))
            }
            _ => None,
        };
    }
    let n = arg(d, pos, info)?;
    match major {
        0 => Some(V::Int(n as i128)),
        1 => Some(V::Int(-1 - n as i128)),
        2 | 3 => {
            let end = pos.checked_add(usize::try_from(n).ok()?)?;
            let b = d.get(*pos..end)?;
            *pos = end;
            Some(if major == 2 { V::Bytes(b.to_vec()) } else { V::Text(text_of(b)) })
        }
        4 => {
            if n > 100_000 {
                return None;
            }
            let mut a = Vec::new();
            for _ in 0..n {
                a.push(item(d, pos, depth + 1, budget)?);
            }
            Some(V::Arr(a))
        }
        5 => {
            if n > 100_000 {
                return None;
            }
            let mut m = Vec::new();
            for _ in 0..n {
                let k = item(d, pos, depth + 1, budget)?;
                let v = item(d, pos, depth + 1, budget)?;
                m.push((k, v));
            }
            Some(V::Map(m))
        }
        6 => Some(V::Tag(n, Box::new(item(d, pos, depth + 1, budget)?))),
        _ => None,
    }
}

// ---- JUMBF boxes ----

struct Boxx {
    typ: [u8; 4],
    /// Content start and end.
    from: usize,
    to: usize,
}

fn boxes(d: &[u8], start: usize, end: usize) -> Vec<Boxx> {
    let mut v = Vec::new();
    let mut p = start;
    while p + 8 <= end {
        let size = u32::from_be_bytes([d[p], d[p + 1], d[p + 2], d[p + 3]]) as usize;
        let typ = [d[p + 4], d[p + 5], d[p + 6], d[p + 7]];
        let (hdr, total) = if size == 1 {
            if p + 16 > end {
                break;
            }
            (16, u64::from_be_bytes(d[p + 8..p + 16].try_into().unwrap_or([0; 8])) as usize)
        } else if size == 0 {
            (8, end - p)
        } else {
            (8, size)
        };
        if total < hdr || p + total > end {
            // Damaged: take what is there.
            v.push(Boxx { typ, from: p + hdr.min(end - p), to: end });
            break;
        }
        v.push(Boxx { typ, from: p + hdr, to: p + total });
        p += total;
    }
    v
}

/// A jumb's description: (type UUID, label).
fn describe(d: &[u8], b: &Boxx) -> Option<(String, String)> {
    let kids = boxes(d, b.from, b.to);
    let jumd = kids.iter().find(|k| &k.typ == b"jumd")?;
    let c = &d[jumd.from..jumd.to];
    if c.len() < 17 {
        return None;
    }
    let uuid = &c[..16];
    let toggles = c[16];
    let label = if toggles & 2 != 0 { text_of(c[17..].split(|&x| x == 0).next().unwrap_or(&[])) } else { String::new() };
    let uuid_text = if uuid[4..].iter().eq([0x00, 0x11, 0x00, 0x10, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71].iter()) { text_of(&uuid[..4]) } else { hex(uuid, 16).replace(' ', "") };
    Some((uuid_text, label))
}

struct Ctx<'a> {
    d: &'a [u8],
    rows: Vec<Vec<String>>,
    manifests: Vec<Manifest>,
    problems: Vec<String>,
    count: usize,
}

#[derive(Default)]
struct Manifest {
    label: String,
    claim: Option<V>,
    /// The claim's bytes as they are in the file, which is what the signature covers.
    claim_bytes: Option<Vec<u8>>,
    assertions: Vec<(String, String, V)>,
    sig: Option<V>,
    others: Vec<(String, String)>,
}

fn kind_name(u: &str) -> &'static str {
    match u {
        "c2pa" => "C2PA manifest store",
        "c2ma" => "C2PA manifest",
        "c2as" => "C2PA assertion store",
        "c2cl" => "C2PA claim",
        "c2cs" => "C2PA claim signature",
        "c2vc" => "C2PA verifiable credential store",
        "c2db" => "C2PA data box store",
        "json" => "JSON",
        "cbor" => "CBOR",
        "bfdb" => "Embedded file",
        "bidb" => "Embedded file",
        "jp2c" => "Codestream",
        "uuid" => "UUID",
        "" => "",
        _ => "",
    }
}

fn content(d: &[u8], b: &Boxx) -> (String, Option<V>) {
    let c = &d[b.from..b.to];
    match &b.typ {
        b"json" => match serde_json::from_slice::<serde_json::Value>(c) {
            Ok(j) => {
                let v = from_json(&j);
                (v.show(400), Some(v))
            }
            Err(e) => (tf!("JSON that doesn't parse: {e}"), None),
        },
        b"cbor" => match cbor(c) {
            Some(v) => (v.show(400), Some(v)),
            None => (tf!("CBOR that doesn't parse ({n} bytes)", n = c.len()), None),
        },
        b"bfdb" => {
            let media = text_of(c.split(|&x| x == 0).next().unwrap_or(&[]));
            (tf!("{n} bytes, {media}", n = c.len()), None)
        }
        b"uuid" | b"free" | b"bidb" | b"jp2c" => (tf!("{n} bytes", n = c.len()), None),
        _ => (tf!("{n} bytes: {h}", n = c.len(), h = hex(c, 8)), None),
    }
}

impl Ctx<'_> {
    /// Walks a jumb: lists it and its children; returns its label.
    fn walk(&mut self, b: &Boxx, depth: usize, manifest: Option<usize>, parent: &str) {
        self.count += 1;
        if self.count > 3000 || depth > 12 {
            return;
        }
        let d = self.d;
        let (uuid, label) = describe(d, b).unwrap_or_default();
        let pad = "  ".repeat(depth);
        self.rows.push(vec![
            format!("{pad}{}", if label.is_empty() { text_of(&b.typ) } else { label.clone() }),
            text_of(&b.typ),
            tr(kind_name(&uuid)).to_string(),
            (b.to - b.from).to_string(),
            String::new(),
        ]);
        let mut manifest = manifest;
        if uuid == "c2ma" {
            self.manifests.push(Manifest { label: label.clone(), ..Default::default() });
            manifest = Some(self.manifests.len() - 1);
        }
        for k in boxes(d, b.from, b.to) {
            match &k.typ {
                b"jumd" => {}
                b"jumb" => self.walk(&k, depth + 1, manifest, &label),
                _ => {
                    let (summary, val) = content(d, &k);
                    self.rows.push(vec![
                        format!("{pad}  {}", text_of(&k.typ)),
                        text_of(&k.typ),
                        String::new(),
                        (k.to - k.from).to_string(),
                        clip(&summary, 300),
                    ]);
                    if let (Some(m), Some(v)) = (manifest, val.clone()) {
                        let ml = &mut self.manifests[m];
                        if uuid == "c2cl" || label.starts_with("c2pa.claim") {
                            ml.claim = Some(v);
                            ml.claim_bytes = Some(d[k.from..k.to].to_vec());
                        } else if label == "c2pa.signature" || uuid == "c2cs" {
                            ml.sig = Some(v);
                        } else if parent == "c2pa.assertions" || parent == "c2pa.assertions.v2" || parent.starts_with("c2pa.assertions") || is_assertion_label(&label) {
                            ml.assertions.push((label.clone(), text_of(&k.typ), v));
                        } else {
                            ml.others.push((label.clone(), summary));
                        }
                    } else if let (Some(m), None) = (manifest, &val)
                        && &k.typ != b"free"
                    {
                        self.manifests[m].others.push((label.clone(), summary));
                    }
                }
            }
        }
    }
}

fn is_assertion_label(l: &str) -> bool {
    !l.is_empty() && (l.starts_with("c2pa.") || l.starts_with("stds.") || l.starts_with("cawg.") || l.starts_with("adobe.") || l.contains('.')) && !l.starts_with("c2pa.claim") && l != "c2pa.signature" && !l.starts_with("c2pa.assertions") && !l.starts_with("c2pa.databoxes") && !l.starts_with("c2pa.credentials")
}

// ---- the certificate ----

pub(super) fn der<'a>(d: &'a [u8], pos: &mut usize) -> Option<(u8, &'a [u8])> {
    let tag = *d.get(*pos)?;
    let l0 = *d.get(*pos + 1)?;
    let (len, hdr) = if l0 < 0x80 {
        (l0 as usize, 2)
    } else {
        let n = (l0 & 0x7F) as usize;
        if n == 0 || n > 4 {
            return None;
        }
        let b = d.get(*pos + 2..*pos + 2 + n)?;
        (b.iter().fold(0usize, |a, &x| (a << 8) | x as usize), 2 + n)
    };
    let start = *pos + hdr;
    let body = d.get(start..start.checked_add(len)?)?;
    *pos = start + len;
    Some((tag, body))
}

fn name_fields(name: &[u8]) -> String {
    let mut out = Vec::new();
    let mut p = 0;
    while let Some((0x31, set)) = der(name, &mut p) {
        let mut q = 0;
        while let Some((0x30, seq)) = der(set, &mut q) {
            let mut r = 0;
            let (Some((0x06, oid)), Some((t, val))) = (der(seq, &mut r), der(seq, &mut r)) else { continue };
            let text = if t == 0x1E { super::utf16(val, false) } else { text_of(val) };
            let key = match oid {
                [0x55, 0x04, 0x03] => "CN",
                [0x55, 0x04, 0x0A] => "O",
                [0x55, 0x04, 0x0B] => "OU",
                [0x55, 0x04, 0x06] => "C",
                [0x55, 0x04, 0x08] => "ST",
                [0x55, 0x04, 0x07] => "L",
                _ => continue,
            };
            out.push(format!("{key}={text}"));
        }
    }
    out.join(", ")
}

fn cert_time(tag: u8, v: &[u8]) -> String {
    let s = text_of(v);
    let s = s.trim_end_matches('Z');
    let full = if tag == 0x17 && s.len() >= 12 {
        let yy: u32 = s[..2].parse().unwrap_or(0);
        format!("{}{s}", if yy < 50 { "20" } else { "19" })
    } else {
        s.to_string()
    };
    if full.len() >= 14 { format!("{}-{}-{} {}:{}:{} UTC", &full[0..4], &full[4..6], &full[6..8], &full[8..10], &full[10..12], &full[12..14]) } else { full }
}

/// (subject, issuer, notBefore, notAfter) of a DER certificate.
fn certificate(d: &[u8]) -> Option<(String, String, String, String)> {
    let mut p = 0;
    let (0x30, cert) = der(d, &mut p)? else { return None };
    let mut q = 0;
    let (0x30, tbs) = der(cert, &mut q)? else { return None };
    let mut r = 0;
    let (mut t, mut body) = der(tbs, &mut r)?;
    if t == 0xA0 {
        (t, body) = der(tbs, &mut r)?;
    }
    let _ = (t, body); // serial
    der(tbs, &mut r)?; // signature algorithm
    let (_, issuer) = der(tbs, &mut r)?;
    let (_, validity) = der(tbs, &mut r)?;
    let (_, subject) = der(tbs, &mut r)?;
    let mut v = 0;
    let (t1, nb) = der(validity, &mut v)?;
    let (t2, na) = der(validity, &mut v)?;
    Some((name_fields(subject), name_fields(issuer), cert_time(t1, nb), cert_time(t2, na)))
}

fn alg_name(i: i128) -> String {
    match i {
        -7 => "ES256 (ECDSA, SHA-256)".into(),
        -35 => "ES384 (ECDSA, SHA-384)".into(),
        -36 => "ES512 (ECDSA, SHA-512)".into(),
        -37 => "PS256 (RSA-PSS, SHA-256)".into(),
        -38 => "PS384 (RSA-PSS, SHA-384)".into(),
        -39 => "PS512 (RSA-PSS, SHA-512)".into(),
        -8 => "EdDSA".into(),
        n => format!("COSE algorithm {n}"),
    }
}

struct Signer {
    algorithm: String,
    subject: String,
    issuer: String,
    from: String,
    to: String,
    chain: usize,
    timestamp: bool,
}

fn signer(sig: &V) -> Option<Signer> {
    let arr = match sig {
        V::Tag(_, inner) => match &**inner {
            V::Arr(a) => a,
            _ => return None,
        },
        V::Arr(a) => a,
        _ => return None,
    };
    let protected = match arr.first()? {
        V::Bytes(b) => cbor(b),
        _ => None,
    };
    let find = |m: &V, key: i128, name: &str| -> Option<V> {
        if let V::Map(entries) = m {
            entries.iter().find(|(k, _)| matches!(k, V::Int(i) if *i == key) || matches!(k, V::Text(t) if t == name)).map(|(_, v)| v.clone())
        } else {
            None
        }
    };
    let alg = protected.as_ref().and_then(|p| find(p, 1, "alg")).and_then(|v| if let V::Int(i) = v { Some(i) } else { None });
    let unprot = arr.get(1)?;
    let chain_v = find(unprot, 33, "x5chain").or_else(|| protected.as_ref().and_then(|p| find(p, 33, "x5chain")));
    let certs: Vec<Vec<u8>> = match chain_v {
        Some(V::Bytes(b)) => vec![b],
        Some(V::Arr(a)) => a.into_iter().filter_map(|v| if let V::Bytes(b) = v { Some(b) } else { None }).collect(),
        _ => Vec::new(),
    };
    let (subject, issuer, from, to) = certs.first().and_then(|c| certificate(c)).unwrap_or_default();
    let timestamp = matches!(unprot, V::Map(m) if m.iter().any(|(k, _)| matches!(k, V::Text(t) if t.starts_with("sigTst"))));
    Some(Signer { algorithm: alg.map(alg_name).unwrap_or_default(), subject, issuer, from, to, chain: certs.len(), timestamp })
}

// ---- evidence ----

fn is_training_label(l: &str) -> bool {
    l.contains("training-mining") || l.contains("ai_generative_training") || l.contains("ai_inference") || l.contains("ai_training") || l.contains("data_mining")
}

fn claim_generator(claim: &V) -> String {
    if let Some(i) = claim.get("claim_generator_info") {
        let one = match i {
            V::Arr(a) => a.first(),
            o => Some(o),
        };
        if let Some(info) = one
            && let Some(n) = info.get("name").and_then(|n| n.text())
        {
            return match info.get("version").and_then(|v| v.text()) {
                Some(v) => format!("{n} {v}"),
                None => n.to_string(),
            };
        }
    }
    claim.get("claim_generator").and_then(|c| c.text()).unwrap_or("").to_string()
}

fn agent_text(v: &V) -> String {
    match v {
        V::Text(t) => t.clone(),
        V::Map(_) => {
            let n = v.get("name").and_then(|n| n.text()).unwrap_or("");
            let ver = v.get("version").and_then(|n| n.text()).unwrap_or("");
            format!("{n} {ver}").trim().to_string()
        }
        _ => String::new(),
    }
}

fn evidence(m: &Manifest, n: usize, gen_name: &str, ev: &mut super::ai::Evidence) {
    let who = if gen_name.is_empty() { String::new() } else { format!(" ({gen_name})") };
    let _ = n;
    for (label, _, v) in &m.assertions {
        if is_training_label(label) {
            continue;
        }
        let is_actions = label.starts_with("c2pa.actions");
        v.walk(&mut |key, val| {
            if let Some(k) = key
                && k.eq_ignore_ascii_case("digitalSourceType")
                && let Some(t) = val.text()
                && let Some((kind, word)) = super::ai::source_type(t)
            {
                ev.add(kind, tf!("C2PA: {label} digitalSourceType {word}{who}"));
            }
            if is_actions && let V::Map(_) = val {
                let action = val.get("action").and_then(|a| a.text()).unwrap_or("");
                if let Some(agent) = val.get("softwareAgent") {
                    let a = agent_text(agent);
                    if let Some(g) = super::ai::generator_name(&a) {
                        let kind = if action == "c2pa.created" { AiKind::Generated } else { AiKind::Edited };
                        ev.add(kind, tf!("C2PA: {action} made with {g} ({a})"));
                    } else if let Some(f) = super::ai::editing_feature(&a) {
                        ev.add(AiKind::Edited, tf!("C2PA: {action} names {f}"));
                    }
                }
                for key in ["description", "reason", "parameters"] {
                    if let Some(t) = val.get(key) {
                        let s = t.show(300);
                        if let Some(f) = super::ai::editing_feature(&s) {
                            ev.add(AiKind::Edited, tf!("C2PA: {action} names {f}"));
                        }
                    }
                }
            }
        });
    }
    if let Some(claim) = &m.claim {
        let g = claim_generator(claim);
        if let Some(name) = super::ai::claim_generator_name(&g) {
            ev.add(AiKind::Generated, tf!("C2PA: the claim generator is {name} ({g})"));
        } else if let Some(f) = super::ai::editing_feature(&g) {
            ev.add(AiKind::Edited, tf!("C2PA: the claim generator names {f}"));
        }
    }
}

pub fn read(d: &[u8], out: &mut Out) {
    let title = tr("Content credentials (C2PA / JUMBF)").to_string();
    let top = boxes(d, 0, d.len());
    if top.is_empty() || !top.iter().any(|b| &b.typ == b"jumb") {
        out.section(Section {
            title,
            rows: vec![(tr("Problem").to_string(), tf!("{n} bytes of JUMBF that don't start with a jumb box; not read. First bytes: {h}", n = d.len(), h = hex(d, 16)))],
            tables: Vec::new(),
        });
        return;
    }
    let mut ctx = Ctx { d, rows: Vec::new(), manifests: Vec::new(), problems: Vec::new(), count: 0 };
    for b in top.iter().filter(|b| &b.typ == b"jumb") {
        ctx.walk(b, 0, None, "");
    }
    let mut structure: Table = table("JUMBF boxes", &["Label", "Type", "Kind", "Size", "Content"]);
    structure.rows = std::mem::take(&mut ctx.rows);
    let mut rows = vec![
        (tr("Content credentials").to_string(), if ctx.manifests.is_empty() { tr("JUMBF found but no C2PA manifest").to_string() } else { tr("This picture carries C2PA content credentials").to_string() }),
        (tr("Manifests").to_string(), ctx.manifests.len().to_string()),
    ];
    let mut tables = vec![structure];
    let mut assertions = table("C2PA assertions", &["Manifest", "Label", "Format", "Content"]);
    let total = ctx.manifests.len();
    for (n, m) in ctx.manifests.iter().enumerate() {
        let tag = if n + 1 == total { tf!("{n} (active)", n = n + 1) } else { (n + 1).to_string() };
        rows.push((tf!("Manifest {n}", n = n + 1), m.label.clone()));
        let g = m.claim.as_ref().map(claim_generator).unwrap_or_default();
        if !g.is_empty() {
            rows.push((tf!("Claim generator ({n})", n = n + 1), g.clone()));
        }
        if let Some(c) = &m.claim {
            for key in ["dc:title", "dc:format", "instanceID", "alg"] {
                if let Some(t) = c.get(key).and_then(|t| t.text()) {
                    rows.push((format!("{key} ({})", n + 1), t.to_string()));
                }
            }
            let mut ct = table("Claim", &["Field", "Value"]);
            ct.title = tf!("Claim of manifest {tag}");
            if let V::Map(entries) = c {
                for (k, v) in entries {
                    ct.rows.push(vec![k.show(60).trim_matches('"').to_string(), v.show(500)]);
                }
            }
            tables.push(ct);
        }
        if let Some(s) = m.sig.as_ref().and_then(signer) {
            if !s.subject.is_empty() {
                rows.push((tf!("Signed by ({n})", n = n + 1), s.subject));
                rows.push((tf!("Certificate issuer ({n})", n = n + 1), s.issuer));
                rows.push((tf!("Certificate valid ({n})", n = n + 1), format!("{} – {}", s.from, s.to)));
            } else {
                rows.push((tf!("Signature ({n})", n = n + 1), tr("present, but the signer's certificate can't be read").to_string()));
            }
            if !s.algorithm.is_empty() {
                rows.push((tf!("Signature algorithm ({n})", n = n + 1), s.algorithm));
            }
            rows.push((tf!("Certificates in chain ({n})", n = n + 1), s.chain.to_string()));
            if s.timestamp {
                rows.push((tf!("Timestamp ({n})", n = n + 1), tr("a trusted timestamp is attached").to_string()));
            }
        } else if m.sig.is_none() {
            rows.push((tf!("Signature ({n})", n = n + 1), tr("not found").to_string()));
        }
        if let (Some(sig), Some(claim)) = (&m.sig, &m.claim_bytes) {
            use super::c2pa_verify::{Chain, Signature};
            let verdict = super::c2pa_verify::verify(sig, claim);
            let who = super::c2pa_verify::signer_name(sig);
            rows.push((tf!("Signature check ({n})", n = n + 1), match &verdict.signature {
                Signature::Valid if who.is_empty() => tr("Valid: the claim is as it was when it was signed. Not checked against a trust list.").to_string(),
                Signature::Valid => tf!("Valid: signed by {who}, and the claim is as it was when signed. Not checked against a trust list."),
                Signature::Invalid => tr("Does NOT match: the claim was changed after it was signed, or it was signed with another key.").to_string(),
                Signature::Unchecked(why) => tf!("Not checked: {why}"),
            }));
            let label = tf!("Certificate chain check ({n})", n = n + 1);
            match verdict.chain {
                Chain::None => {}
                Chain::Complete { certificates, root } => rows.push((label, tf!("{certificates} certificate(s), each signed by the next, ending at {root}'s own certificate. Not checked against a trust list."))),
                Chain::Open { certificates, issuer } => rows.push((label, tf!("{certificates} certificate(s), each signed by the next; the last was issued by {issuer}, whose certificate isn't in the file. Not checked against a trust list."))),
                Chain::Broken { at } => rows.push((label, tf!("Certificate {at} is NOT signed by the one above it."))),
                Chain::Unchecked(why) => rows.push((label, tf!("Not checked: {why}"))),
            }
        }
        for (label, fmt, v) in &m.assertions {
            assertions.rows.push(vec![tag.clone(), label.clone(), fmt.clone(), v.show(700)]);
        }
        evidence(m, n, &g, &mut out.evidence);
        if out.facts.software.is_none() && n + 1 == total && !g.is_empty() {
            out.facts.software = Some(g);
        }
    }
    rows.push((
        tr("Verification").to_string(),
        tr("The signature and the certificate chain are checked here. The picture's own hashes aren't, and nothing is checked against a list of authorities to trust.").to_string(),
    ));
    for p in &ctx.problems {
        rows.push((tr("Problem").to_string(), p.clone()));
    }
    if !assertions.rows.is_empty() {
        tables.push(assertions);
    }
    out.section(Section { title, rows, tables });
}
