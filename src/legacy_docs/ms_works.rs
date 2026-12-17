//! Microsoft Works word processor documents (.WPS), the DOS versions 1 and 2: text only.
//!
//! What this reads is described by the National Archives' PRONOM entry fmt/163 (Works for DOS 1 to 3 and Works 2 for
//! Windows, which says there is no published specification, and gives a signature of a byte, 0xFE, eighteen bytes
//! and 0xD0) and by the way libwps (Fridrich Strba, Laurent Alonso and others, MPL/LGPL; `WPSHeader.cpp`, `WPS4.cpp`
//! and `WPS4Text.cpp` of version 0.4) recognises and reads these files, read as a description of the bytes and with no
//! code taken:
//! - Byte 0 is 1 for the DOS versions (a larger number, up to 6, means Works for Windows 2, 3 or 4, which are the same
//!   kind of file with more in them and aren't read here) and byte 1 is 0xFE. The header is 0x100 bytes.
//! - At 0x1E are four long offsets: where the page header text begins, where the footer text begins, where the main text
//!   begins and where the text ends; a header or footer that isn't there has the same offset as the next. At 0x2E is
//!   the length of the file. Everything between 0x100 and the first offset is the file's tables.
//! - Text is one byte a character in the PC's code page (437 or 850; the word at 0x10 holds the page's number in bits 4
//!   to 14). CR LF ends a paragraph (the LF ends it), 0x0B is a line break, 0x0C a page break, 0x09 a tab, 0x11 a hard
//!   hyphen, 0x12 a hard space, 0x1F an optional hyphen, 0xCA a hard space, and codes below 0x10 stand for footnote
//!   marks, fields and pictures.
//! - The characters' and paragraphs' formats (bold, italic, alignment, tabs) are in tables after the text, pointed to
//!   from the header; they aren't read here.
//!
//! This is as far as the reader goes: detection, the text, a header and footer, page breaks, and notes. It was not
//! checked against a real Works file (none could be fetched), so the confidence is never above Medium. Works 3 and
//! later for Windows are OLE files and aren't read; Works for the Macintosh is another format.

use super::{Block, Builder, Confidence, Doc};
use crate::i18n::{tf, tr};

const HEADER: usize = 0x100;

fn long(bytes: &[u8], at: usize) -> usize {
    bytes.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

/// The four text limits and the file length the header gives, if they lie in order inside the file.
fn limits(bytes: &[u8]) -> Option<([usize; 4], usize)> {
    if bytes.len() < HEADER || bytes[0] != 1 || bytes[1] != 0xFE {
        return None;
    }
    let l = [long(bytes, 0x1E), long(bytes, 0x22), long(bytes, 0x26), long(bytes, 0x2A)];
    let eof = long(bytes, 0x2E);
    let start = l[0].max(HEADER);
    let ordered = start <= l[1] && l[1] <= l[2] && l[2] <= l[3] && l[3] > HEADER;
    (ordered && l[3] <= bytes.len() && eof <= bytes.len()).then_some((l, eof))
}

pub fn probe(bytes: &[u8]) -> Option<(Confidence, String)> {
    if bytes.len() < HEADER || bytes[0] != 1 || bytes[1] != 0xFE {
        return None;
    }
    Some(match limits(bytes) {
        Some((l, _)) => (Confidence::Medium, tf!("the Works DOS header (01 FE) with text limits 0x{:X} to 0x{:X} in order inside the file", l[2], l[3])),
        None => (Confidence::Low, tr("the Works DOS header (01 FE), but the text limits at 0x1E don't make sense").into()),
    })
}

/// A stretch of text: paragraphs into the builder, or flattened for a header or footer.
fn text_of(bytes: &[u8], from: usize, to: usize, set: &'static crate::charset::Charset, b: &mut Builder, doc: &mut Doc) {
    let mut unknown: Option<(usize, usize)> = None;
    let to = to.min(bytes.len());
    for (at, &c) in bytes.iter().enumerate().take(to).skip(from) {
        b.at = Some(at);
        match c {
            0 | 0x0D => {}
            0x0A | 0x0B => b.end_paragraph(),
            0x0C => b.block(Block::PageBreak),
            0x09 => b.push('\t'),
            0x11 => b.push('-'),
            0x12 | 0xCA => b.push('\u{A0}'),
            0x1F => {}
            0x01..=0x0F => {
                unknown.get_or_insert((at, b.blocks_so_far()));
            }
            0x10 | 0x13..=0x1E => {}
            _ => b.push(crate::ansi_art::glyph(set, c)),
        }
    }
    if let Some((at, block)) = unknown {
        doc.problem(at, block, tr("Footnote marks, fields and pictures (codes below 16) aren't shown; the first is here.").into(), false);
    }
}

pub fn read(bytes: &[u8]) -> Result<Doc, String> {
    let (l, _) = limits(bytes).ok_or_else(|| tr("This isn't a Works for DOS file, or its text limits are wrong.").to_string())?;
    let page = (usize::from(u16::from_le_bytes([bytes[0x10], bytes[0x11]])) >> 4) & 0x7FF;
    let set = crate::charset::known(if page == 850 { "cp850" } else { "cp437" });
    let mut doc = Doc { format: "Microsoft Works (DOS)".into(), ..Doc::default() };
    let start = l[0].max(HEADER);
    let mut front = Vec::new();
    for (from, to, header) in [(start, l[1], true), (l[1], l[2], false)] {
        if to > from {
            let mut h = Builder { width: 1, ..Builder::default() };
            let mut scratch = Doc::default();
            text_of(bytes, from, to, set, &mut h, &mut scratch);
            let text: Vec<String> = h.finish().iter().filter_map(|x| if let Block::Paragraph { runs, .. } = x { Some(runs.iter().map(|r| r.text.as_str()).collect::<String>()) } else { None }).collect();
            let line = text.join(" ").trim().to_string();
            if !line.is_empty() {
                front.push(if header { Block::Header(line) } else { Block::Footer(line) });
            }
        }
    }
    let mut b = Builder { width: 1, ..Builder::default() };
    text_of(bytes, l[2].max(HEADER), l[3], set, &mut b, &mut doc);
    front.append(&mut b.finish());
    doc.blocks = front;
    doc.problem(l[2].max(HEADER), 0, tr("Bold, italic, alignment, tabs and other formats are in tables Works keeps after the text, which aren't read; only the text is shown.").into(), false);
    doc.notes.push(tf!("The text is read in the PC's code page {}.", if page == 850 { 850 } else { 437 }));
    doc.notes.push(tr("Read from a description of the format, not checked against a real Works file.").into());
    doc.problems.sort_by_key(|p| p.at);
    Ok(doc)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::legacy_docs::to_text;

    pub fn sample() -> Vec<u8> {
        let mut f = vec![0u8; HEADER];
        f[0] = 1;
        f[1] = 0xFE;
        f[0x10..0x12].copy_from_slice(&0x1B50u16.to_le_bytes()); // code page 437 in bits 4 to 14
        let head = b"Works memo";
        let foot = b"page &p";
        let body = b"Dear Pat,\r\nThe caf\x82 is shut.\x0b\x11\x12Ok\r\n\x0cNew page\r\n";
        let h0 = f.len();
        f.extend_from_slice(head);
        let h1 = f.len();
        f.extend_from_slice(foot);
        let h2 = f.len();
        f.extend_from_slice(body);
        let h3 = f.len();
        for (i, v) in [h0, h1, h2, h3, h3].iter().enumerate() {
            f[0x1E + 4 * i..0x22 + 4 * i].copy_from_slice(&(*v as u32).to_le_bytes());
        }
        f
    }

    #[test]
    fn a_works_dos_file_reads_as_text_with_header_footer_and_page_break() {
        let bytes = sample();
        let (confidence, why) = probe(&bytes).unwrap();
        assert_eq!(confidence, Confidence::Medium, "{why}");
        let doc = read(&bytes).unwrap();
        assert_eq!(doc.blocks[0], Block::Header("Works memo".into()));
        assert_eq!(doc.blocks[1], Block::Footer("page &p".into()));
        let text = to_text(&doc);
        assert!(text.starts_with("Dear Pat,\nThe caf\u{E9} is shut.\n-\u{A0}Ok\n\u{C}New page\n"), "{text:?}");
        let Block::Paragraph { runs, .. } = &doc.blocks[2] else { panic!() };
        let (a, z) = runs[0].src.unwrap();
        assert_eq!(&bytes[a..z], b"Dear Pat,");
        assert!(doc.notes.iter().any(|n| n.contains("not checked against a real")));
    }

    #[test]
    fn bad_limits_leave_low_and_other_files_are_none() {
        let mut bad = sample();
        bad[0x2A..0x2E].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
        assert_eq!(probe(&bad).unwrap().0, Confidence::Low);
        assert!(read(&bad).is_err());
        assert!(probe(b"plain text of some length, but nothing else").is_none());
        assert!(probe(&[0u8; 300]).is_none());
        let mut windows = sample();
        windows[0] = 4;
        assert!(probe(&windows).is_none());
    }

    #[test]
    fn truncations_and_random_bytes_never_panic() {
        let bytes = sample();
        for n in 0..bytes.len() {
            let _ = probe(&bytes[..n]);
            let _ = read(&bytes[..n]);
        }
        let mut x: u32 = 3;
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
