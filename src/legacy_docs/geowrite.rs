//! geoWrite documents, version 2.x, from the Commodore 64's GEOS (and the C128's and Plus/4's).
//!
//! A geoWrite document is a GEOS VLIR file: a file made of up to 127 numbered records. Limoniter's disk readers hand a
//! VLIR file out as a CVT file (the form GEOS files travel in on other machines), which is what this reads:
//! - Block 0 (254 bytes): the 30-byte directory entry (its structure byte, offset 21, is 1 for VLIR) and the words
//!   "PRG formatted GEOS file" from offset 30. Block 1 (254 bytes): the GEOS information sector without its two link
//!   bytes, so the class name "Write Image V2.1" (20 bytes) is at offset 0x149 and geoWrite's own settings start at 0x87.
//!   Block 2 (254 bytes): for each of the 127 records the number of 254-byte blocks and the used bytes of the last
//!   (counting the link byte, so the data is one less). Then the records, each padded to whole blocks.
//! - Michael Steil's article "File Format and Pagination" (pagetable.com, part 7 of his geoWrite series, with the
//!   reverse-engineered source at github.com/mist64/geowrite, whose own additions are in the public domain) says what
//!   a record holds, read here as a description and with no code taken: records 0 to 60 are pages, 61 the header, 62
//!   the footer, 64 to 126 pictures. A page record starts with a 27-byte ruler (`0x11`, margins, eight tab stops,
//!   the paragraph margin, and at offset 23 the alignment in bits 0 and 1 and the line spacing in bits 2 and 3) and a
//!   4-byte font and style (`0x17`, a word with the font number above the 6-bit point size, then the style bits:
//!   underline 0x80, bold 0x40, reverse 0x20, italic 0x10, outline 0x08, superscript 0x04, subscript 0x02). These
//!   repeat the state at the end of the page before, so they are only read for their values. The text follows in ASCII:
//!   0x0D ends a paragraph, 0x09 is a tab, 0x0C a page break, 0x00 the end, 0x11 a new ruler (a paragraph's first
//!   character), 0x17 a new font and style, 0x10 a picture (5 bytes: the width in bytes, the height in dots and the
//!   record the picture is in).
//!
//! Nothing here has been checked against a real geoWrite document, only against files made from the article (none
//! could be fetched from a public archive that allows it), so the reader says so in its notes. Pictures are named in
//! the notes with their offset and not decoded; fonts and sizes, margins, tab stops and line spacing are named too, as
//! the model has no place for them. Characters above 127 are shown as a replacement mark, as the article doesn't say
//! which set they belong to. geoWrite 1.x is not read: its page layout is not described anywhere found.

use super::{Align, Block, Builder, Confidence, Doc};
use crate::i18n::{tf, tr};

const BLOCK: usize = 254;
/// Where the records begin in a CVT file: three blocks come first.
const RECORDS: usize = 3 * BLOCK;
/// The class name in the information block.
const CLASS: usize = 0x149;
const HEADER_RECORD: usize = 61;
const FOOTER_RECORD: usize = 62;
const PAGES: usize = 61;

/// The version in the class name ("Write Image V2.1"), if this is a geoWrite CVT file at all.
fn class_version(bytes: &[u8]) -> Option<String> {
    if bytes.len() < RECORDS || !bytes[30..].starts_with(b"PRG formatted GEOS file") || bytes[21] != 1 {
        return None;
    }
    let class = &bytes[CLASS..CLASS + 20];
    let text: String = class.iter().take_while(|b| **b != 0).map(|b| if (0x20..0x7F).contains(b) { *b as char } else { '?' }).collect();
    text.strip_prefix("Write Image V").map(|v| v.trim_end().to_string())
}

/// One record: its bytes, if the table and the file say it's there. Also where it starts in the file.
fn record(bytes: &[u8], n: usize) -> Option<(&[u8], usize)> {
    let mut at = RECORDS;
    for i in 0..=n.min(126) {
        let (blocks, last) = (usize::from(bytes[2 * BLOCK + 2 * i]), usize::from(bytes[2 * BLOCK + 2 * i + 1]));
        let size = blocks * BLOCK;
        if i == n {
            if blocks == 0 {
                return None;
            }
            let len = (size - BLOCK + last.saturating_sub(1)).min(size);
            let end = (at + len).min(bytes.len());
            return (at < bytes.len()).then(|| (&bytes[at..end], at));
        }
        at += size;
    }
    None
}

/// Whether a page record starts as the article says: a ruler, then a font and style at offset 27.
fn framed(rec: &[u8]) -> bool {
    rec.len() >= 31 && rec[0] == 0x11 && rec[27] == 0x17
}

pub fn probe(bytes: &[u8]) -> Option<(Confidence, String)> {
    let version = class_version(bytes)?;
    let first = record(bytes, 0);
    let ok = first.is_some_and(|(r, _)| framed(r));
    let two = version.starts_with('2');
    Some(match (two, ok) {
        (true, true) => (Confidence::High, tf!("a GEOS VLIR file of class Write Image V{}, whose first page starts with the ruler and font records", version)),
        (true, false) => (Confidence::Medium, tf!("a GEOS VLIR file of class Write Image V{}, but its first page doesn't start as geoWrite 2's pages do", version)),
        (false, _) => (Confidence::Low, tf!("a GEOS VLIR file of class Write Image V{}: version 1 of geoWrite isn't known to this reader", version)),
    })
}

/// What a run of text is in at this point.
#[derive(Default)]
struct State {
    align: u8,
    style: u8,
}

fn apply(b: &mut Builder, st: &State) {
    b.style.bold = st.style & 0x40 != 0;
    b.style.italic = st.style & 0x10 != 0;
    b.style.underline = st.style & 0x80 != 0;
    b.style.superscript = st.style & 0x04 != 0;
    b.style.subscript = st.style & 0x02 != 0;
}

/// What the reader skipped, once each, with the first place.
#[derive(Default)]
struct Skipped {
    list: Vec<(String, usize, usize)>,
}

impl Skipped {
    fn add(&mut self, what: &str, at: usize, block: usize) {
        if !self.list.iter().any(|(w, _, _)| w == what) {
            self.list.push((what.to_string(), at, block));
        }
    }
}

/// The text of one record into the builder, from the byte after its 31-byte start.
fn read_record(b: &mut Builder, rec: &[u8], base: usize, st: &mut State, skipped: &mut Skipped, doc: &mut Doc) {
    let mut i = 31;
    st.align = rec[23] & 3;
    st.style = rec[30];
    apply(b, st);
    while i < rec.len() {
        let c = rec[i];
        let at = base + i;
        b.at = Some(at);
        b.width = 1;
        i += 1;
        match c {
            0 => break,
            0x0D => {
                b.align = if st.align == 1 { Align::Centre } else { Align::Left };
                if st.align >= 2 {
                    skipped.add(tr("right-aligned and justified paragraphs (shown left-aligned)"), at, b.blocks_so_far());
                }
                b.end_paragraph();
            }
            0x09 => b.push('\t'),
            0x0C => b.block(Block::PageBreak),
            0x11 => {
                if let Some(ruler) = rec.get(i - 1..i + 26) {
                    st.align = ruler[23] & 3;
                    skipped.add(tr("margins, tab stops and line spacing"), at, b.blocks_so_far());
                    i += 26;
                } else {
                    doc.problem(at, b.blocks_so_far(), tr("A ruler is cut short here, so the page stops.").into(), true);
                    return;
                }
            }
            0x17 => {
                if let Some(card) = rec.get(i..i + 3) {
                    st.style = card[2];
                    skipped.add(tr("fonts and sizes"), at, b.blocks_so_far());
                    if st.style & 0x28 != 0 {
                        skipped.add(tr("outline and reverse styles"), at, b.blocks_so_far());
                    }
                    apply(b, st);
                    i += 3;
                } else {
                    doc.problem(at, b.blocks_so_far(), tr("A font and style record is cut short here, so the page stops.").into(), true);
                    return;
                }
            }
            0x10 => {
                if let Some(pic) = rec.get(i..i + 4) {
                    let (w, h, n) = (u32::from(pic[0]) * 8, u16::from_le_bytes([pic[1], pic[2]]), pic[3]);
                    doc.problem(at, b.blocks_so_far(), tf!("A picture, {} by {} dots, kept in record {}; pictures aren't shown.", w, h, n), false);
                    i += 4;
                } else {
                    doc.problem(at, b.blocks_so_far(), tr("A picture record is cut short here, so the page stops.").into(), true);
                    return;
                }
            }
            0x20..=0x7E => b.push(c as char),
            _ => {
                skipped.add(tr("characters above 127 and other control codes (shown as a replacement mark)"), at, b.blocks_so_far());
                if c >= 0x80 {
                    b.push('\u{FFFD}');
                }
            }
        }
    }
}

/// The text of a header or footer record, flattened to one line.
fn flat(rec: &[u8]) -> String {
    let mut out = String::new();
    let mut i = 31;
    while i < rec.len() {
        match rec[i] {
            0 => break,
            0x0D => out.push(' '),
            0x11 => i += 26,
            0x17 => i += 3,
            0x10 => i += 4,
            c @ 0x20..=0x7E => out.push(c as char),
            _ => {}
        }
        i += 1;
    }
    out.trim().to_string()
}

pub fn read(bytes: &[u8]) -> Result<Doc, String> {
    let version = class_version(bytes).ok_or_else(|| tr("This isn't a geoWrite file.").to_string())?;
    let mut doc = Doc { format: format!("geoWrite {version}"), ..Doc::default() };
    let mut b = Builder { width: 1, ..Builder::default() };
    let mut st = State::default();
    let mut skipped = Skipped::default();
    let mut pages = 0;
    for n in 0..PAGES {
        let Some((rec, base)) = record(bytes, n) else { break };
        if !framed(rec) {
            doc.problem(base, b.blocks_so_far(), tf!("Page {} doesn't start with the ruler and font records, so the pages stop here.", n + 1), true);
            break;
        }
        if pages > 0 {
            b.block(Block::PageBreak);
        }
        pages += 1;
        read_record(&mut b, rec, base, &mut st, &mut skipped, &mut doc);
    }
    if pages == 0 {
        return Err(tr("This geoWrite file has no readable first page.").into());
    }
    let mut blocks = b.finish();
    let mut front = Vec::new();
    for (n, header) in [(HEADER_RECORD, true), (FOOTER_RECORD, false)] {
        if let Some((rec, _)) = record(bytes, n)
            && framed(rec)
        {
            let text = flat(rec);
            if !text.is_empty() {
                front.push(if header { Block::Header(text) } else { Block::Footer(text) });
            }
        }
    }
    front.append(&mut blocks);
    doc.blocks = front;
    // The blocks gained a header and a footer in front, so the markers' places move with them.
    let shift = doc.blocks.iter().take_while(|x| matches!(x, Block::Header(_) | Block::Footer(_))).count();
    for p in &mut doc.problems {
        p.block += shift;
    }
    for (what, at, block) in skipped.list {
        doc.problem(at, block + shift, tf!("geoWrite's {} aren't carried over (the first is here).", what), false);
    }
    doc.notes.push(tr("Read from the format as described, not checked against a real geoWrite document.").into());
    doc.problems.sort_by_key(|p| p.at);
    Ok(doc)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::legacy_docs::to_text;

    /// A 27-byte ruler with this alignment.
    fn ruler(align: u8) -> Vec<u8> {
        let mut r = vec![0u8; 27];
        r[0] = 0x11;
        r[3] = 0xE0; // the right margin, 480 dots
        r[4] = 0x01;
        r[23] = align;
        r
    }

    fn card(style: u8) -> Vec<u8> {
        vec![0x17, 0x09, 0x02, style]
    }

    /// A page record: ruler, font and style, text.
    pub fn page(align: u8, style: u8, text: &[u8]) -> Vec<u8> {
        let mut r = ruler(align);
        r.extend(card(style));
        r.extend_from_slice(text);
        r.push(0);
        r
    }

    /// A CVT file with these records (by number).
    pub fn cvt(records: &[(usize, Vec<u8>)]) -> Vec<u8> {
        let mut out = vec![0u8; RECORDS];
        out[..4].copy_from_slice(&[0x83, 0x06, 0x0B, b'L']);
        out[21] = 1;
        out[22] = 7;
        out[30..30 + 23].copy_from_slice(b"PRG formatted GEOS file");
        out[CLASS..CLASS + 16].copy_from_slice(b"Write Image V2.1");
        let mut body = Vec::new();
        let mut sorted = records.to_vec();
        sorted.sort_by_key(|(n, _)| *n);
        for (n, data) in sorted {
            let blocks = data.len().div_ceil(BLOCK);
            out[2 * BLOCK + 2 * n] = blocks as u8;
            out[2 * BLOCK + 2 * n + 1] = (data.len() - (blocks - 1) * BLOCK + 1) as u8;
            body.extend_from_slice(&data);
            body.resize(body.len().div_ceil(BLOCK) * BLOCK, 0);
        }
        out.extend(body);
        out
    }

    pub fn sample() -> Vec<u8> {
        let mut p0 = Vec::new();
        p0.extend_from_slice(b"Dear Tony,\r");
        p0.extend_from_slice(&ruler(1));
        p0.extend_from_slice(b"A centred line\r");
        p0.extend_from_slice(&ruler(0));
        p0.extend_from_slice(b"Plain, ");
        p0.extend(card(0x40));
        p0.extend_from_slice(b"bold");
        p0.extend(card(0x90));
        p0.extend_from_slice(b" italic and underlined");
        p0.extend(card(0));
        p0.extend_from_slice(b".\r");
        p0.extend_from_slice(&[0x10, 5, 40, 0, 64]);
        p0.extend_from_slice(b"\rA tab:\there.\r");
        let mut p1 = page(0, 0, b"Second page, with a long paragraph that goes on and on across what would be many lines of a screen because geoWrite wraps it itself.\r\r");
        p1.pop();
        let header = page(0, 0, b"Letters\r");
        let footer = page(0, 0, b"Page &\r");
        cvt(&[(0, page(0, 0, &p0)), (1, p1), (61, header), (62, footer)])
    }

    #[test]
    fn a_geowrite_file_reads_with_its_styles_pages_header_and_footer() {
        let bytes = sample();
        let (confidence, why) = probe(&bytes).unwrap();
        assert_eq!(confidence, Confidence::High, "{why}");
        assert!(why.contains("Write Image V2.1"), "{why}");
        let doc = read(&bytes).unwrap();
        assert_eq!(doc.format, "geoWrite 2.1");
        assert_eq!(doc.blocks[0], Block::Header("Letters".into()));
        assert_eq!(doc.blocks[1], Block::Footer("Page &".into()));
        let text = to_text(&doc);
        assert!(text.contains("Dear Tony,\nA centred line\nPlain, bold italic and underlined.\n"), "{text:?}");
        assert!(text.contains("A tab:\there.\n\u{C}Second page, with a long paragraph"), "{text:?}");
        let Block::Paragraph { runs, align } = &doc.blocks[3] else { panic!("{:?}", doc.blocks) };
        assert_eq!(*align, Align::Centre);
        assert_eq!(runs[0].text, "A centred line");
        let Block::Paragraph { runs, .. } = &doc.blocks[4] else { panic!() };
        assert!(runs.iter().any(|r| r.text == "bold" && r.style.bold && !r.style.italic));
        assert!(runs.iter().any(|r| r.text == " italic and underlined" && r.style.italic && r.style.underline && !r.style.bold));
        // The bytes link: the first run's range is where its text is in the file.
        let Block::Paragraph { runs, .. } = &doc.blocks[2] else { panic!() };
        let (a, z) = runs[0].src.unwrap();
        assert_eq!(&bytes[a..z], b"Dear Tony,");
    }

    #[test]
    fn pictures_and_skipped_settings_are_noted_with_offsets() {
        let doc = read(&sample()).unwrap();
        assert!(doc.problems.iter().any(|p| p.text.contains("64 by") || p.text.contains("40 by 40") || p.text.contains("record 64")), "{:?}", doc.problems);
        assert!(doc.notes.iter().any(|n| n.contains("At byte 0x") && n.contains("margins")), "{:?}", doc.notes);
        assert!(doc.notes.iter().any(|n| n.contains("not checked against a real")));
    }

    #[test]
    fn other_files_are_not_geowrite() {
        assert!(probe(b"hello world").is_none());
        assert!(probe(&[0u8; 2000]).is_none());
        let mut paint = sample();
        paint[CLASS..CLASS + 16].copy_from_slice(b"Paint Image V1.1");
        assert!(probe(&paint).is_none());
        let mut v1 = sample();
        v1[CLASS + 14] = b'1';
        v1[CLASS + 13] = b'1';
        assert_eq!(probe(&v1).unwrap().0, Confidence::Low);
        let mut unframed = sample();
        unframed[RECORDS] = 0x41;
        assert_eq!(probe(&unframed).unwrap().0, Confidence::Medium);
        assert!(read(&unframed).is_err());
    }

    #[test]
    fn truncations_and_random_bytes_never_panic() {
        let bytes = sample();
        for n in 0..bytes.len() {
            let cut = &bytes[..n];
            let _ = probe(cut);
            let _ = read(cut);
        }
        let mut x: u32 = 12345;
        for round in 0..200 {
            let mut junk = sample();
            for _ in 0..(round % 40 + 1) {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                let at = (x >> 8) as usize % junk.len();
                junk[at] = (x >> 24) as u8;
            }
            let _ = probe(&junk);
            let _ = read(&junk);
        }
    }
}
