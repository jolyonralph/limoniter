//! Recorded metadata, read whatever file it came in: EXIF (every IFD: IFD0, Exif, GPS, Interoperability, IFD1 and
//! its thumbnail, and maker notes where they're known), IPTC-IIM, XMP, ICC profiles, Photoshop's image resources and
//! C2PA content credentials. For `image_meta`.
//!
//! `read` takes the raw blocks a format reader found (`Payloads`) and returns sections, tables, the summary facts,
//! the location, the orientation, embedded pictures and the AI verdict. The readers live in `image_tags/`: `exif`
//! (TIFF structure and the standards' tag names), `makernote` (the makers' formats and tag names), `iptc`, `xmp`,
//! `icc`, `photoshop`, `c2pa` (JUMBF boxes, CBOR, the signer's certificate) and `ai` (what counts as evidence).
//! Every reader copes with damaged data: what can't be read is said so in the table and the rest is read.

mod ai;
mod c2pa;
mod c2pa_verify;
#[cfg(test)]
mod c2pa_test_keys;
mod exif;
mod icc;
mod iptc;
mod makernote;
mod makernote_decode;
mod names;
mod photoshop;
mod xmp;
#[cfg(test)]
mod tests;

use crate::i18n::tr;
use crate::image_meta::{Payloads, Section, Table, Tags};

/// A few facts for the summary, filled by the readers (the EXIF first, then XMP and IPTC where EXIF has none).
#[derive(Default)]
pub(crate) struct Facts {
    pub make: Option<String>,
    pub model: Option<String>,
    pub lens: Option<String>,
    pub taken: Option<String>,
    pub exposure: Option<String>,
    pub software: Option<String>,
    pub author: Option<String>,
    pub copyright: Option<String>,
}

impl Facts {
    fn fill(slot: &mut Option<String>, value: String) {
        let value = value.trim().to_string();
        if slot.is_none() && !value.is_empty() {
            *slot = Some(value);
        }
    }
    pub fn rows(&self) -> Vec<(String, String)> {
        let mut rows = Vec::new();
        let camera = match (&self.make, &self.model) {
            (Some(make), Some(model)) => {
                if model.to_lowercase().starts_with(&make.to_lowercase()) {
                    Some(model.clone())
                } else {
                    Some(format!("{make} {model}"))
                }
            }
            (Some(x), None) | (None, Some(x)) => Some(x.clone()),
            _ => None,
        };
        for (key, value) in [
            ("Camera", camera),
            ("Lens", self.lens.clone()),
            ("Taken", self.taken.clone()),
            ("Exposure", self.exposure.clone()),
            ("Software", self.software.clone()),
            ("Author", self.author.clone()),
            ("Copyright", self.copyright.clone()),
        ] {
            if let Some(value) = value {
                rows.push((tr(key).to_string(), value));
            }
        }
        rows
    }
}

/// What every reader adds to.
pub(crate) struct Out {
    pub tags: Tags,
    pub facts: Facts,
    pub evidence: ai::Evidence,
}

impl Out {
    pub fn section(&mut self, s: Section) {
        self.tags.sections.push(s);
    }
    pub fn embed(&mut self, label: String, bytes: Vec<u8>) {
        if !self.tags.embedded.iter().any(|(_, b)| *b == bytes) {
            self.tags.embedded.push((label, bytes));
        }
    }
}

pub fn read(payloads: &Payloads) -> Tags {
    let mut out = Out { tags: Tags::default(), facts: Facts::default(), evidence: ai::Evidence::default() };

    // The blocks to read: the format's own, and what Photoshop's resources and TIFF's tags carry inside them.
    let mut exif: Vec<(String, Vec<u8>)> = payloads.exif.iter().map(|b| (String::new(), b.clone())).collect();
    let mut xmp: Vec<(String, String)> = payloads.xmp.iter().map(|b| (String::new(), b.clone())).collect();
    let mut iptc: Vec<(String, Vec<u8>)> = payloads.iptc.iter().map(|b| (String::new(), b.clone())).collect();
    let mut icc: Option<(String, Vec<u8>)> = payloads.icc.clone().map(|b| (String::new(), b));
    let mut jumbf: Vec<Vec<u8>> = payloads.jumbf.clone();

    // EXIF first: its IFD0 may carry XMP, IPTC, Photoshop and ICC as tags (a TIFF's way).
    let mut exif_done = Vec::new();
    for (i, (label, data)) in exif.iter().enumerate() {
        let label = if i > 0 && label.is_empty() { crate::i18n::tf!("block {n}", n = i + 1) } else { label.clone() };
        let found = exif::read(data, &label, payloads.tiff_file, &mut out);
        exif_done.push(found);
    }
    let mut photoshop: Vec<(String, Vec<u8>)> = payloads.photoshop.iter().map(|b| (String::new(), b.clone())).collect();
    for found in exif_done.into_iter().flatten().flatten() {
        match found {
            exif::Inner::Xmp(text) => {
                if !xmp.iter().any(|(_, t)| *t == text) {
                    xmp.push((tr("from TIFF tags").to_string(), text));
                }
            }
            exif::Inner::Iptc(b) => {
                if !iptc.iter().any(|(_, t)| *t == b) {
                    iptc.push((tr("from TIFF tags").to_string(), b));
                }
            }
            exif::Inner::Photoshop(b) => {
                if !photoshop.iter().any(|(_, t)| *t == b) {
                    photoshop.push((tr("from TIFF tags").to_string(), b));
                }
            }
            exif::Inner::Icc(b) => {
                if icc.is_none() {
                    icc = Some((tr("from TIFF tags").to_string(), b));
                }
            }
        }
    }
    // Photoshop's resources: read them, which may yield more IPTC, XMP, ICC, EXIF and thumbnails.
    let mut ps_sections = Vec::new();
    for (label, block) in &photoshop {
        let found = photoshop::read(block, label, &mut out);
        ps_sections.push(found.section);
        for b in found.iptc {
            if !iptc.iter().any(|(_, t)| *t == b) {
                iptc.push((tr("from Photoshop resources").to_string(), b));
            }
        }
        for t in found.xmp {
            if !xmp.iter().any(|(_, x)| *x == t) {
                xmp.push((tr("from Photoshop resources").to_string(), t));
            }
        }
        if let Some(b) = found.icc
            && icc.is_none()
        {
            icc = Some((tr("from Photoshop resources").to_string(), b));
        }
        for b in found.exif {
            if !exif.iter().any(|(_, t)| *t == b) {
                let label = tr("from Photoshop resources").to_string();
                exif::read(&b, &label, false, &mut out);
                exif.push((label, b));
            }
        }
    }
    for (label, block) in &iptc {
        iptc::read(block, label, &mut out);
    }
    for (label, text) in &xmp {
        xmp::read(text, label, &mut out);
    }
    if let Some((label, data)) = &icc {
        icc::read(data, label, &mut out);
    }
    for s in ps_sections {
        out.section(s);
    }
    for block in jumbf.drain(..) {
        c2pa::read(&block, &mut out);
    }
    for (place, key, text) in &payloads.texts {
        ai::from_text(place, key, text, &mut out.evidence);
    }

    let Out { mut tags, facts, evidence } = out;
    tags.summary = facts.rows();
    tags.ai = evidence.finish();
    if let Some(ai) = &tags.ai {
        let mut rows: Vec<(String, String)> = Vec::new();
        rows.push((
            tr("Verdict").to_string(),
            match ai.kind {
                crate::image_meta::AiKind::Generated => tr("AI Generated").to_string(),
                crate::image_meta::AiKind::Edited => tr("AI Edited").to_string(),
            },
        ));
        for (n, e) in ai.evidence.iter().enumerate() {
            rows.push((crate::i18n::tf!("Evidence {n}", n = n + 1), e.clone()));
        }
        rows.push((
            tr("Note").to_string(),
            tr("Only recorded metadata is read; watermarks inside the pixels (SynthID and the like) can't be seen this way.").to_string(),
        ));
        tags.sections.insert(0, Section { title: tr("AI indicators").to_string(), rows, tables: Vec::new() });
    }
    tags
}

// ---- small helpers shared by the readers ----

/// Bytes as hex, at most `max` of them.
pub(crate) fn hex(bytes: &[u8], max: usize) -> String {
    let mut s = String::new();
    for (i, b) in bytes.iter().take(max).enumerate() {
        if i > 0 {
            s.push(' ');
        }
        s.push_str(&format!("{b:02X}"));
    }
    if bytes.len() > max {
        s.push('…');
    }
    s
}

/// Latin-1 (the way IPTC and old EXIF text without a charset is read) as a string.
pub(crate) fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

/// UTF-8 if it is, else Latin-1.
pub(crate) fn text_of(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => latin1(bytes),
    }
}

#[allow(clippy::chunks_exact_to_as_chunks)]
pub(crate) fn utf16(bytes: &[u8], le: bool) -> String {
    let units: Vec<u16> =
        bytes.chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
    String::from_utf16_lossy(&units)
}

/// A number with no trailing zeros.
pub(crate) fn num(v: f64) -> String {
    if !v.is_finite() {
        return if v.is_nan() { "?".to_string() } else if v > 0.0 { "∞".to_string() } else { "-∞".to_string() };
    }
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-" || s == "-0" { "0".to_string() } else { s.to_string() }
}

pub(crate) fn table(title: &str, columns: &[&str]) -> Table {
    Table { title: tr(title).to_string(), columns: columns.iter().map(|c| tr(c).to_string()).collect(), rows: Vec::new() }
}

/// Text cut to `max` characters with a note.
pub(crate) fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max).collect();
        format!("{cut}…")
    }
}

/// Standard base64 (what XMP thumbnails use), ignoring whitespace; None if it isn't.
pub(crate) fn base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}
