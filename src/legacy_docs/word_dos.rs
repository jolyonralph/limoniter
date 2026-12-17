//! Microsoft Word for DOS documents, versions 1 to 5.5 (the ones that start with the bytes 31 BE 00 00 00 AB).
//!
//! What this reads is described by chapter 16 of Gunter Born's "The File Formats Handbook" (1995, "MS-Word format", for
//! Word 3, 4 and 5; the text as kept at msxnet.org/word2rtf/formats/ffh-dosword5), read as a description and not
//! copied, and by the National Archives' PRONOM entries for Word for DOS (x-fmt/274 and its notes), which give the
//! signature `31 BE 00 00 00 AB` and say that the word at offset 96 is always 0 in Word for DOS:
//! - A 128-byte header (a block; everything is in blocks of 128 bytes): at 0x0E the file offset after the last
//!   character of text, at 0x12 the block of the paragraph formats, 0x14 footnotes, 0x16 section formats, 0x18 sections,
//!   0x1A page breaks, 0x1C file information, and at 0x6A the number of blocks the file uses.
//! - The text starts at 0x80, one byte a character in the PC's code page (437 in the United States, 850 in much of
//!   Europe; the file doesn't say, so 437 is assumed and noted). CR LF ends a paragraph, 0x0B is a line break, 0x0C a page
//!   break, 0x09 a tab, 0x1F an optional hyphen, 0xC4 a protected hyphen, 0xFF a protected space, 1 the page number, 2 the
//!   date, 3 the time and 5 a footnote without a mark.
//! - The character formats are in blocks from the first block after the text up to the paragraph formats, the paragraph
//!   formats from the block at 0x12. A block holds the offset of its first character (4 bytes), up to 18 entries of an
//!   end offset (4 bytes) and the place of the format (2 bytes, counted from byte 4 of the block, 0xFFFF for the
//!   standard format), the formats themselves from the end of the block backwards, and in the last byte the number
//!   of entries. A format is a length byte and then that many: for characters the template, the typeface (bit 0 bold,
//!   bit 1 italic, the font number above), the size in half points, the attributes (bit 0 underline, 1 strike-out, 2
//!   double strike-out, 7 hidden) and the position (1 to 127 superscript, 128 to 255 subscript); for paragraphs the template,
//!   the alignment (the low two bits of the next byte: left, centre, right, justified) and, at the 17th byte, a header
//!   and footer byte (bit 0 set for a footer, bits 1 to 3 for the pages it is on).
//!
//! How it differs from Windows Write: Write has this header too (bytes 0x31 0xBE or 0x32 0xBE, 0x00 0x00, 0xAB) but sets
//! the word at offset 96 to the number of blocks; Word for DOS leaves it 0. This reader takes only files where it is 0
//! and whose blocks make sense, and the Windows Write reader takes the rest (it also has a Medium guess for a file with no
//! count, which can be the same file; the two don't both say High).
//!
//! Not checked against a real Word for DOS file (none could be fetched), only against files built from the book, so the
//! confidence is never above Medium and the notes say so. Word 6 for DOS and the files of Word's later Windows versions
//! are different and aren't read. Fonts, sizes, indents, tabs, line spacing, sections and footnote tables are not
//! carried over and are named in the notes.

use super::{Align, Block, Builder, Confidence, Doc, Style};
use crate::i18n::{tf, tr};

const BLOCK: usize = 128;
const MAX_BLOCKS: usize = 16384;

fn word(bytes: &[u8], at: usize) -> usize {
    bytes.get(at..at + 2).map_or(0, |b| usize::from(u16::from_le_bytes([b[0], b[1]])))
}

fn long(bytes: &[u8], at: usize) -> usize {
    bytes.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

/// Whether the header says Word for DOS: the signature, a zero at 96, and an end of text and a paragraph block that
/// lie inside the file.
fn header_fits(bytes: &[u8]) -> Option<String> {
    if bytes.len() < BLOCK || !bytes.starts_with(&[0x31, 0xBE, 0, 0, 0, 0xAB]) || word(bytes, 96) != 0 {
        return None;
    }
    let fc_mac = long(bytes, 14);
    let para = word(bytes, 18);
    let first_format = fc_mac.div_ceil(BLOCK);
    if fc_mac < BLOCK || fc_mac > bytes.len() || para < first_format || para * BLOCK >= bytes.len() {
        return None;
    }
    let used = word(bytes, 0x6A);
    Some(if used > 0 && used * BLOCK >= para * BLOCK && used <= bytes.len().div_ceil(BLOCK) {
        tf!("the header 31 BE 00 00 00 AB with 0 at offset 96 (Write has a block count there), text up to 0x{:X} and formats from block {}, and {} blocks used", fc_mac, para, used)
    } else {
        tf!("the header 31 BE 00 00 00 AB with 0 at offset 96 (Write has a block count there), text up to 0x{:X} and formats from block {}", fc_mac, para)
    })
}

pub fn probe(bytes: &[u8]) -> Option<(Confidence, String)> {
    header_fits(bytes).map(|why| (Confidence::Medium, why))
}

/// An entry of a format block: where it ends and its bytes.
struct Fod<'a> {
    lim: usize,
    prop: &'a [u8],
}

fn fods(bytes: &[u8], first: usize, end: usize) -> Vec<Fod<'_>> {
    let mut out = Vec::new();
    for page in first..end.min(first + MAX_BLOCKS) {
        let base = page * BLOCK;
        let Some(block) = bytes.get(base..base + BLOCK) else { break };
        for i in 0..usize::from(block[127]).min(18) {
            let at = 4 + 6 * i;
            let lim = u32::from_le_bytes([block[at], block[at + 1], block[at + 2], block[at + 3]]) as usize;
            let bf = usize::from(u16::from_le_bytes([block[at + 4], block[at + 5]]));
            let prop = if bf == 0xFFFF || 4 + bf >= 127 {
                &[][..]
            } else {
                let p = 4 + bf;
                &block[p + 1..(p + 1 + usize::from(block[p])).min(127)]
            };
            out.push(Fod { lim, prop });
        }
    }
    out
}

/// Where the text's characters are in the format lists: moves forward as the offset grows.
struct Walker<'a> {
    list: &'a [Fod<'a>],
    at: usize,
}

impl<'a> Walker<'a> {
    fn prop(&mut self, offset: usize) -> &'a [u8] {
        while self.at < self.list.len() && offset >= self.list[self.at].lim {
            self.at += 1;
        }
        self.list.get(self.at).map_or(&[][..], |f| f.prop)
    }
}

pub fn read(bytes: &[u8]) -> Result<Doc, String> {
    header_fits(bytes).ok_or_else(|| tr("This isn't a Word for DOS file.").to_string())?;
    let fc_mac = long(bytes, 14);
    let text = &bytes[BLOCK..fc_mac];
    let first_format = fc_mac.div_ceil(BLOCK);
    let para_block = word(bytes, 18);
    let chars = fods(bytes, first_format, para_block);
    let footnote_block = word(bytes, 0x14).max(para_block);
    let paras = fods(bytes, para_block, footnote_block);
    let mut doc = Doc { format: "Word for DOS".into(), ..Doc::default() };
    let mut b = Builder { width: 1, ..Builder::default() };
    let (mut cw, mut pw) = (Walker { list: &chars, at: 0 }, Walker { list: &paras, at: 0 });
    let mut front: Vec<Block> = Vec::new();
    let mut hf = String::new();
        let (mut hidden, mut right_aligned, mut specials) = (None, None, None);
    let set = crate::charset::known("cp437");
    let mut i = 0;
    while i < text.len() {
        let off = BLOCK + i;
        let c = text[i];
        i += 1;
        let cp = cw.prop(off);
        let pp = pw.prop(off);
        let flag = pp.get(16).copied().unwrap_or(0);
        let in_hf = flag & 0x0E != 0;
        let attr = cp.get(3).copied().unwrap_or(0);
        let pos = cp.get(5).copied().unwrap_or(0);
        b.at = Some(off);
        b.style = Style { bold: cp.get(1).is_some_and(|v| v & 1 != 0), italic: cp.get(1).is_some_and(|v| v & 2 != 0), underline: attr & 1 != 0, strike: attr & 6 != 0, superscript: (1..128).contains(&pos), subscript: pos >= 128, ..Style::default() };
        if attr & 0x80 != 0 {
            hidden.get_or_insert((off, b.blocks_so_far()));
        }
        let out = |ch: char, b: &mut Builder, hf: &mut String| {
            if in_hf {
                hf.push(ch);
            } else {
                b.push(ch);
            }
        };
        match c {
            0x0D => {
                if text.get(i) == Some(&0x0A) {
                    i += 1;
                }
                if in_hf {
                    let line = std::mem::take(&mut hf);
                    if !line.trim().is_empty() {
                        front.push(if flag & 1 != 0 { Block::Footer(line.trim().to_string()) } else { Block::Header(line.trim().to_string()) });
                    }
                } else {
                    let align = pp.get(1).map_or(0, |v| v & 3);
                    b.align = if align == 1 { Align::Centre } else { Align::Left };
                    if align >= 2 {
                        right_aligned.get_or_insert((off, b.blocks_so_far()));
                    }
                    b.end_paragraph();
                }
            }
            0x0A => {}
            0x0B => {
                if !in_hf {
                    b.end_paragraph();
                }
            }
            0x0C => {
                if !in_hf {
                    b.block(Block::PageBreak);
                }
            }
            0x09 => out('\t', &mut b, &mut hf),
            0x1F => {}
            0xC4 => out('-', &mut b, &mut hf),
            0xFF => out(' ', &mut b, &mut hf),
            1..=3 | 5 => {
                specials.get_or_insert((off, b.blocks_so_far()));
                let mark = match c {
                    1 => "#",
                    2 => "[date]",
                    3 => "[time]",
                    _ => "",
                };
                for ch in mark.chars() {
                    out(ch, &mut b, &mut hf);
                }
            }
            0x20.. => out(crate::ansi_art::glyph(set, c), &mut b, &mut hf),
            _ => {}
        }
    }
    let mut blocks = b.finish();
    front.append(&mut blocks);
    doc.blocks = front;
    let shift = doc.blocks.iter().take_while(|x| matches!(x, Block::Header(_) | Block::Footer(_))).count();
    for (what, found) in [
        (tr("Hidden text is shown as ordinary text."), hidden),
        (tr("Right-aligned and justified paragraphs are shown left-aligned."), right_aligned),
        (tr("The page number, date and time marks are shown as #, [date] and [time]."), specials),
    ] {
        if let Some((at, block)) = found {
            doc.problem(at, block + shift, what.into(), false);
        }
    }
    doc.problem(BLOCK, 0, tr("Fonts, sizes, indents, tab stops, line spacing, sections and footnote tables aren't carried over; a line break (0x0B) starts a new paragraph.").into(), false);
    doc.notes.push(tr("The text is read in the PC's code page 437; a file from a machine set up for 850 shows some accented letters differently.").into());
    doc.notes.push(tr("Read from the format as described, not checked against a real Word for DOS file.").into());
    doc.problems.sort_by_key(|p| p.at);
    Ok(doc)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::legacy_docs::to_text;

    fn put_long(v: &mut [u8], at: usize, n: usize) {
        v[at..at + 4].copy_from_slice(&(n as u32).to_le_bytes());
    }

    /// A format block: entries of (end offset, format bytes without the length byte).
    fn format_block(first: usize, entries: &[(usize, Option<Vec<u8>>)]) -> Vec<u8> {
        let mut b = vec![0u8; BLOCK];
        put_long(&mut b, 0, first);
        let mut top = 127;
        for (i, (lim, fmt)) in entries.iter().enumerate() {
            put_long(&mut b, 4 + 6 * i, *lim);
            let bf = match fmt {
                None => 0xFFFF,
                Some(f) => {
                    top -= f.len() + 1;
                    b[top] = f.len() as u8;
                    b[top + 1..top + 1 + f.len()].copy_from_slice(f);
                    top - 4
                }
            };
            b[4 + 6 * i + 4..4 + 6 * i + 6].copy_from_slice(&(bf as u16).to_le_bytes());
        }
        b[127] = entries.len() as u8;
        b
    }

    pub fn build(text: &[u8], chars: &[(usize, Option<Vec<u8>>)], paras: &[(usize, Option<Vec<u8>>)], pn_mac: u16) -> Vec<u8> {
        let mut f = vec![0u8; BLOCK];
        f[..6].copy_from_slice(&[0x31, 0xBE, 0, 0, 0, 0xAB]);
        f.extend_from_slice(text);
        let fc_mac = f.len();
        f.resize(f.len().div_ceil(BLOCK) * BLOCK, 0);
        f.extend(format_block(BLOCK, chars));
        let para_block = f.len() / BLOCK;
        f.extend(format_block(BLOCK, paras));
        let after = f.len() / BLOCK;
        put_long(&mut f, 14, fc_mac);
        f[18..20].copy_from_slice(&(para_block as u16).to_le_bytes());
        for at in [0x14, 0x16, 0x18, 0x1A, 0x1C] {
            f[at..at + 2].copy_from_slice(&(after as u16).to_le_bytes());
        }
        f[0x6A..0x6C].copy_from_slice(&(after as u16).to_le_bytes());
        f[96..98].copy_from_slice(&pn_mac.to_le_bytes());
        f
    }

    pub fn sample() -> Vec<u8> {
        let text = b"Dear Sir\r\nWe regret the caf\x82 is closed.\r\nBye\r\n";
        // "Dear Sir\r\n" (10) centred; then bold for "regret" (offset 13 to 19 of the text); then underline for "Bye".
        let n1 = BLOCK + 10;
        let bold_from = BLOCK + 10 + 3;
        let bold_to = bold_from + 6;
        let line2 = BLOCK + 10 + 31;
        let end = BLOCK + text.len();
        build(
            text,
            &[(bold_from, None), (bold_to, Some(vec![0, 1, 0, 0, 0, 0])), (line2, None), (end, Some(vec![0, 0, 0, 1, 0, 0])), (end + 100, None)],
            &[(n1, Some(vec![0, 1])), (end + 100, None)],
            0,
        )
    }

    #[test]
    fn a_word_dos_file_reads_with_character_and_paragraph_formats() {
        let bytes = sample();
        let (confidence, why) = probe(&bytes).unwrap();
        assert_eq!(confidence, Confidence::Medium, "{why}");
        assert!(why.contains("offset 96"), "{why}");
        let doc = read(&bytes).unwrap();
        assert_eq!(to_text(&doc), "Dear Sir\nWe regret the caf\u{E9} is closed.\nBye\n");
        let Block::Paragraph { align, .. } = &doc.blocks[0] else { panic!() };
        assert_eq!(*align, Align::Centre);
        let Block::Paragraph { runs, .. } = &doc.blocks[1] else { panic!() };
        assert!(runs.iter().any(|r| r.text == "regret" && r.style.bold && !r.style.italic), "{runs:?}");
        let Block::Paragraph { runs, .. } = &doc.blocks[2] else { panic!() };
        assert!(runs[0].style.underline);
        assert!(doc.notes.iter().any(|n| n.contains("not checked against a real")));
    }

    #[test]
    fn a_header_a_page_break_and_other_codes() {
        let text = b"Header line\r\nBody\x0c\r\nNext\x0b\xffpage\x1f\r\n";
        let bytes = build(text, &[(BLOCK + text.len(), None)], &[(BLOCK + 13, Some(vec![0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2])), (BLOCK + text.len(), None)], 0);
        let doc = read(&bytes).unwrap();
        assert_eq!(doc.blocks[0], Block::Header("Header line".into()));
        let text = to_text(&doc);
        assert!(text.contains("Body\n") && text.contains('\u{C}'), "{text:?}");
        assert!(text.contains("Next\n page\n"), "{text:?}");
    }

    #[test]
    fn write_files_with_a_block_count_are_not_claimed() {
        let mut write = sample();
        write[96] = 7;
        assert!(probe(&write).is_none());
        assert!(read(&write).is_err());
        let mut other = sample();
        other[0] = 0x32;
        assert!(probe(&other).is_none());
    }

    #[test]
    fn plain_text_and_random_bytes_are_not_word() {
        assert!(probe(b"Just some text, not a Word file.").is_none());
        assert!(probe(&[0u8; 400]).is_none());
        assert!(probe(&[0x31, 0xBE, 0, 0, 0, 0xAB]).is_none());
    }

    #[test]
    fn truncations_and_random_bytes_never_panic() {
        let bytes = sample();
        for n in 0..bytes.len() {
            let _ = probe(&bytes[..n]);
            let _ = read(&bytes[..n]);
        }
        let mut x: u32 = 7;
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
