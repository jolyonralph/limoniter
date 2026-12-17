//! MacWrite documents, versions 4.5 to 5.01 (the Claris MacWrite 5 line), from the data fork of the Macintosh file.
//!
//! The format is described by the way libmwaw (Laurent Alonso and others, MPL/LGPL; `MacWrtParser.cxx`) reads it, read
//! as a description of the bytes with no code taken; Apple never published a description of MacWrite's files that
//! could be found, so there is no first-hand source for this reader. All numbers are big-endian.
//! - A 40-byte header: the version word (6 for 4.5 to 5.01; 3 for 1.0 to 2.2, which is laid out differently and isn't read
//!   here), the numbers of paragraphs of the three parts, a byte that hides the first page's header and footer, the first page
//!   number at 16, and at 18 the file offset of a free list. Then 120 bytes of printing information, and three 46-byte
//!   window records for the footer, the header and the main text, in that order. A window record has, from its 12th
//!   byte, the offset (4 bytes) and length (2) of its list of paragraphs, then the same for the line heights.
//! - A list of paragraphs is 16-byte entries: the height (negative for a picture, 0 for a ruler), the position, the page
//!   (1 byte), a status byte (the alignment in bits 0 and 1, bit 3 for compressed text, bit 5 when the alignment is set
//!   on the paragraph itself), the offset of its data (3 bytes) and the length (2), and the paragraph's own format (2
//!   bytes: bits 1 to 7 bold, italic, underline, outline, shadow, superscript, subscript).
//! - A text entry is the number of characters (2 bytes), the characters, a pad to an even place, the length in bytes of
//!   the format list (a multiple of 6) and the formats: the character where it starts (2), the size (1), the style
//!   (1: bit 0 bold, 1 italic, 2 underline, 3 outline, 4 shadow, 5 superscript, 6 subscript) and the font number (2).
//!   Characters are in the Macintosh character set; 0x0D ends a paragraph and 0x09 is a tab.
//!   Compressed text packs each character in a nibble that indexes a table of fifteen common letters, or 0xF and two
//!   nibbles for any other character.
//! - A ruler entry (length 34) holds the left and right margins, the alignment (0 left, 1 centre, 2 right, 3 justified),
//!   the number of tabs, the spacing and the tabs.
//!
//! What needs the resource fork, which isn't here: the compression table (a `STR ` resource 700; the usual one, " etnroaisdlhcfp",
//! is used and noted), and the names of the fonts. Not checked against a real MacWrite file (none could be fetched), so
//! the confidence is never above Medium, and the notes say so. Page breaks are the places where the saved page
//! number goes up. Pictures, fonts, sizes, margins, tabs and line spacing are named in the notes, not carried over.

use super::{Align, Block, Builder, Confidence, Doc, Style};
use crate::i18n::{tf, tr};

const HEADER: usize = 40;
const PRINT_INFO: usize = 0x78;
const WINDOW: usize = 46;
const WINDOWS_AT: usize = HEADER + PRINT_INFO;
const USUAL_TABLE: &[u8; 15] = b" etnroaisdlhcfp";
const MAX_ENTRIES: usize = 100_000;

fn be16(b: &[u8], at: usize) -> Option<usize> {
    b.get(at..at + 2).map(|v| usize::from(u16::from_be_bytes([v[0], v[1]])))
}

fn be32(b: &[u8], at: usize) -> Option<usize> {
    b.get(at..at + 4).map(|v| u32::from_be_bytes([v[0], v[1], v[2], v[3]]) as usize)
}

/// One entry of a list of paragraphs.
struct Entry {
    height: i16,
    page: u8,
    status: u8,
    begin: usize,
    len: usize,
    format: usize,
}

/// A window's paragraph entries: (main, header, footer).
fn entries(bytes: &[u8], window: usize) -> Option<Vec<Entry>> {
    let rec = WINDOWS_AT + window * WINDOW;
    let (at, len) = (be32(bytes, rec + 12)?, be16(bytes, rec + 16)?);
    if len == 0 {
        return Some(Vec::new());
    }
    if len % 16 != 0 || at.checked_add(len)? > bytes.len() || len / 16 > MAX_ENTRIES {
        return None;
    }
    let mut out = Vec::new();
    for e in bytes[at..at + len].as_chunks::<16>().0.iter() {
        out.push(Entry {
            height: i16::from_be_bytes([e[0], e[1]]),
            page: e[4],
            status: e[8],
            begin: usize::from(e[9]) << 16 | usize::from(u16::from_be_bytes([e[10], e[11]])),
            len: usize::from(u16::from_be_bytes([e[12], e[13]])),
            format: usize::from(u16::from_be_bytes([e[14], e[15]])),
        });
    }
    Some(out)
}

/// Whether the header, the window records and the main window's paragraph list fit together.
fn fits(bytes: &[u8]) -> bool {
    if bytes.len() < WINDOWS_AT + 3 * WINDOW || be16(bytes, 0) != Some(6) {
        return false;
    }
    if (2..8).step_by(2).any(|at| be16(bytes, at).is_none_or(|n| n >= 0x8000)) {
        return false;
    }
    if be32(bytes, 18).is_none_or(|p| p >= bytes.len()) {
        return false;
    }
    // The main window is the third record; its list has to be valid and its entries inside the file.
    entries(bytes, 2).is_some_and(|list| !list.is_empty() && list.iter().all(|e| e.begin.saturating_add(e.len) <= bytes.len()))
}

pub fn probe(bytes: &[u8]) -> Option<(Confidence, String)> {
    if be16(bytes, 0) != Some(6) {
        return None;
    }
    fits(bytes).then(|| (Confidence::Medium, tr("version word 6 (MacWrite 4.5 to 5.01), the three window records and a main paragraph list that lies inside the file").into()))
}

/// The characters of a text entry, with the byte of each; or `None` if the entry doesn't hold together.
fn chars(bytes: &[u8], e: &Entry, compressed_seen: &mut bool) -> Option<(Vec<(u8, usize)>, usize)> {
    let n = be16(bytes, e.begin)?;
    let end = e.begin.checked_add(e.len)?;
    let start = e.begin + 2;
    let mut out = Vec::new();
    let mut at;
    if e.status & 8 == 0 {
        if n + 2 >= e.len {
            return None;
        }
        for i in 0..n {
            out.push((*bytes.get(start + i)?, start + i));
        }
        at = start + n;
    } else {
        *compressed_seen = true;
        let mut nibble = 0usize;
        let next = |nibble: &mut usize| -> Option<(u8, usize)> {
            let p = start + *nibble / 2;
            if p >= end {
                return None;
            }
            let v = *bytes.get(p)?;
            let r = if (*nibble).is_multiple_of(2) { v >> 4 } else { v & 15 };
            *nibble += 1;
            Some((r, p))
        };
        for _ in 0..n {
            let (v, p) = next(&mut nibble)?;
            if v == 15 {
                let (hi, _) = next(&mut nibble)?;
                let (lo, _) = next(&mut nibble)?;
                out.push((hi << 4 | lo, p));
            } else {
                out.push((USUAL_TABLE[usize::from(v)], p));
            }
        }
        at = start + nibble.div_ceil(2);
    }
    if !(at - e.begin).is_multiple_of(2) {
        at += 1;
    }
    Some((out, at))
}

fn style_from(flags: u8, shifted: bool) -> Style {
    let f = if shifted { flags >> 1 } else { flags };
    Style { bold: f & 1 != 0, italic: f & 2 != 0, underline: f & 4 != 0, superscript: f & 0x20 != 0, subscript: f & 0x40 != 0, ..Style::default() }
}

/// One text entry's paragraph into the builder.
fn text_entry(bytes: &[u8], e: &Entry, align: u8, b: &mut Builder, compressed: &mut bool, doc: &mut Doc, skipped: &mut Vec<String>) -> Option<()> {
    let (text, at) = chars(bytes, e, compressed)?;
    let size = be16(bytes, at)?;
    if size % 6 != 0 || at + 2 + size > e.begin + e.len {
        return None;
    }
    let mut formats = Vec::new();
    for f in bytes[at + 2..at + 2 + size].as_chunks::<6>().0.iter() {
        formats.push((usize::from(u16::from_be_bytes([f[0], f[1]])), style_from(f[3], false)));
    }
    let base = style_from((e.format & 0xFF) as u8, true);
    let mut next = 0;
    b.style = if formats.first().is_some_and(|f| f.0 == 0) { formats[0].1 } else { base };
    let set = crate::charset::known("mac-roman");
    let mut unknown = None;
    for (i, (c, src)) in text.iter().enumerate() {
        while next < formats.len() && formats[next].0 <= i {
            b.style = formats[next].1;
            next += 1;
        }
        b.at = Some(*src);
        match c {
            0x0D => {
                b.align = if align == 1 { Align::Centre } else { Align::Left };
                b.end_paragraph();
            }
            0x09 => b.push('\t'),
            0x11 => b.push('\u{2318}'),
            0x14 => b.push('\u{F8FF}'),
            0..=0x1E => {
                unknown.get_or_insert((*src, b.blocks_so_far()));
            }
            _ => b.push(crate::ansi_art::glyph(set, *c)),
        }
    }
    if let Some((src, block)) = unknown {
        doc.problem(src, block, tr("Control codes in this text aren't shown; the first is here.").into(), false);
    }
    if align >= 2 && !skipped.iter().any(|s| s.contains("right")) {
        skipped.push(tr("right-aligned and justified paragraphs (shown left-aligned)").into());
    }
    Some(())
}

/// A window's text as paragraphs: for the main text with page breaks, for the header and footer flattened.
fn window(bytes: &[u8], list: &[Entry], with_pages: bool, doc: &mut Doc, compressed: &mut bool, skipped: &mut Vec<String>) -> Vec<Block> {
    let mut b = Builder { width: 1, ..Builder::default() };
    let mut align = 0u8;
    let mut page = list.first().map_or(0, |e| e.page);
    for e in list {
        if with_pages && e.page > page {
            b.block(Block::PageBreak);
            page = e.page;
        }
        if e.height < 0 {
            doc.problem(e.begin, b.blocks_so_far(), tr("A picture sits here; pictures aren't shown.").into(), false);
            continue;
        }
        if e.height == 0 {
            // A ruler: its alignment applies to the paragraphs after it.
            if e.len == 34 {
                align = bytes.get(e.begin + 4).copied().unwrap_or(0) & 3;
            }
            continue;
        }
        let this = if e.status & 0x20 != 0 { e.status & 3 } else { align };
        if text_entry(bytes, e, this, &mut b, compressed, doc, skipped).is_none() {
            doc.problem(e.begin, b.blocks_so_far(), tr("A paragraph's data doesn't hold together, so it is left out.").into(), false);
        }
    }
    b.finish()
}

pub fn read(bytes: &[u8]) -> Result<Doc, String> {
    if !fits(bytes) {
        return Err(tr("This isn't a MacWrite 4.5 to 5 file, or its paragraph lists lie outside the file.").into());
    }
    let mut doc = Doc { format: "MacWrite 4.5-5".into(), ..Doc::default() };
    let (mut compressed, mut skipped) = (false, Vec::<String>::new());
    let mut front = Vec::new();
    for (win, header) in [(1usize, true), (0, false)] {
        let list = entries(bytes, win).unwrap_or_default();
        let mut scratch = Doc::default();
        let blocks = window(bytes, &list, false, &mut scratch, &mut compressed, &mut skipped);
        let text: Vec<String> = blocks.iter().filter_map(|x| if let Block::Paragraph { runs, .. } = x { Some(runs.iter().map(|r| r.text.as_str()).collect::<String>()) } else { None }).collect();
        let line = text.join(" ").trim().to_string();
        if !line.is_empty() {
            front.push(if header { Block::Header(line) } else { Block::Footer(line) });
        }
    }
    let main = entries(bytes, 2).unwrap_or_default();
    let mut blocks = window(bytes, &main, true, &mut doc, &mut compressed, &mut skipped);
    let shift = front.len();
    for p in &mut doc.problems {
        p.block += shift;
    }
    front.append(&mut blocks);
    doc.blocks = front;
    if compressed {
        doc.problem(HEADER, 0, tr("Some text is compressed; the file's own table of letters is in the resource fork, which isn't here, so the usual table is used and the text may be wrong.").into(), false);
    }
    doc.problem(WINDOWS_AT, 0, tf!("MacWrite's fonts and sizes, margins, tab stops and line spacing{} aren't carried over.", if skipped.is_empty() { String::new() } else { format!(", {}", skipped.join(", ")) }), false);
    doc.notes.push(tr("Page breaks are where the saved page number goes up.").into());
    doc.notes.push(tr("Read from a description of the format, not checked against a real MacWrite file.").into());
    doc.problems.sort_by_key(|p| p.at);
    Ok(doc)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::legacy_docs::to_text;

    fn put16(v: &mut [u8], at: usize, n: usize) {
        v[at..at + 2].copy_from_slice(&(n as u16).to_be_bytes());
    }

    fn put32(v: &mut [u8], at: usize, n: usize) {
        v[at..at + 4].copy_from_slice(&(n as u32).to_be_bytes());
    }

    /// A plain text entry: count, characters, pad, format list.
    fn text_data(text: &[u8], formats: &[(usize, u8)]) -> Vec<u8> {
        let mut d = (text.len() as u16).to_be_bytes().to_vec();
        d.extend_from_slice(text);
        if d.len() % 2 == 1 {
            d.push(0);
        }
        d.extend_from_slice(&((formats.len() * 6) as u16).to_be_bytes());
        for (pos, style) in formats {
            d.extend_from_slice(&(*pos as u16).to_be_bytes());
            d.extend_from_slice(&[12, *style, 0, 3]);
        }
        d
    }

    /// Entries: (height, page, status, data, paragraph format).
    pub fn build(main: &[(i16, u8, u8, Vec<u8>, u16)], header: &[(i16, u8, u8, Vec<u8>, u16)]) -> Vec<u8> {
        let mut f = vec![0u8; WINDOWS_AT + 3 * WINDOW];
        put16(&mut f, 0, 6);
        put16(&mut f, 2, main.len());
        put16(&mut f, 4, header.len());
        for (win, list) in [(2usize, main), (1, header)] {
            if list.is_empty() {
                continue;
            }
            // The data first, then the list that points to it.
            let mut rows = Vec::new();
            for (h, page, status, data, fmt) in list {
                let at = f.len();
                f.extend_from_slice(data);
                let mut e = [0u8; 16];
                e[..2].copy_from_slice(&h.to_be_bytes());
                e[4] = *page;
                e[8] = *status;
                e[9] = (at >> 16) as u8;
                e[10..12].copy_from_slice(&(at as u16).to_be_bytes());
                e[12..14].copy_from_slice(&(data.len() as u16).to_be_bytes());
                e[14..16].copy_from_slice(&fmt.to_be_bytes());
                rows.extend_from_slice(&e);
            }
            let at = f.len();
            f.extend_from_slice(&rows);
            let rec = WINDOWS_AT + win * WINDOW;
            put32(&mut f, rec + 12, at);
            put16(&mut f, rec + 16, rows.len());
        }
        let len = f.len();
        put32(&mut f, 18, len - 16);
        f
    }

    pub fn sample() -> Vec<u8> {
        let mut ruler = vec![0u8; 34];
        ruler[4] = 1; // centred
        let mut left = vec![0u8; 34];
        left[4] = 0;
        build(
            &[
                (0, 0, 0, ruler, 0),
                (14, 0, 0, text_data(b"A Centred Title\r", &[]), 0),
                (0, 0, 0, left, 0),
                (14, 0, 0, text_data(b"Plain, bold and caf\x8e\r", &[(0, 0), (7, 1), (11, 0)]), 0),
                (14, 1, 0x20, text_data(b"On page two\r", &[]), 0x02),
            ],
            &[(14, 0, 0, text_data(b"Memo\r", &[]), 0)],
        )
    }

    #[test]
    fn a_macwrite_file_reads_with_rulers_styles_pages_and_header() {
        let bytes = sample();
        let (confidence, why) = probe(&bytes).unwrap();
        assert_eq!(confidence, Confidence::Medium, "{why}");
        let doc = read(&bytes).unwrap();
        assert_eq!(doc.blocks[0], Block::Header("Memo".into()));
        assert_eq!(to_text(&doc), "A Centred Title\nPlain, bold and caf\u{E9}\n\u{C}On page two\n");
        let Block::Paragraph { align, .. } = &doc.blocks[1] else { panic!("{:?}", doc.blocks) };
        assert_eq!(*align, Align::Centre);
        let Block::Paragraph { runs, .. } = &doc.blocks[2] else { panic!() };
        assert!(runs.iter().any(|r| r.text == "bold" && r.style.bold), "{runs:?}");
        let Block::Paragraph { runs, .. } = &doc.blocks[4] else { panic!("{:?}", doc.blocks) };
        assert!(runs[0].style.bold, "the paragraph's own format is bold: {runs:?}");
        let (a, z) = runs[0].src.unwrap();
        assert_eq!(&bytes[a..z], b"On page two");
        assert!(doc.notes.iter().any(|n| n.contains("not checked against a real")));
    }

    #[test]
    fn compressed_text_is_decoded_with_the_usual_table_and_noted() {
        // "te" is nibbles 2 and 1 (the table's third and second letters), "\x8e" is F 8 E.
        let data = {
            let mut d = 3u16.to_be_bytes().to_vec();
            d.extend_from_slice(&[0x21, 0xF8, 0xE0]);
            d.push(0);
            d.extend_from_slice(&0u16.to_be_bytes());
            d
        };
        let bytes = build(&[(14, 0, 8, data, 0)], &[]);
        let doc = read(&bytes).unwrap();
        assert_eq!(to_text(&doc), "te\u{E9}\n");
        assert!(doc.notes.iter().any(|n| n.contains("compressed")), "{:?}", doc.notes);
    }

    #[test]
    fn other_files_are_not_macwrite() {
        assert!(probe(b"plain text").is_none());
        assert!(probe(&[0u8; 400]).is_none());
        let mut old = sample();
        put16(&mut old, 0, 3);
        assert!(probe(&old).is_none());
        let mut bad = sample();
        let n = bad.len();
        put32(&mut bad, WINDOWS_AT + 2 * WINDOW + 12, n);
        assert!(probe(&bad).is_none());
        assert!(read(&bad).is_err());
    }

    #[test]
    fn truncations_and_random_bytes_never_panic() {
        let bytes = sample();
        for n in 0..bytes.len() {
            let _ = probe(&bytes[..n]);
            let _ = read(&bytes[..n]);
        }
        let mut x: u32 = 5;
        for round in 0..300 {
            let mut junk = sample();
            for _ in 0..(round % 30 + 1) {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                let at = (x >> 8) as usize % junk.len();
                junk[at] = (x >> 24) as u8;
            }
            let _ = probe(&junk);
            let _ = read(&junk);
        }
    }
}
