//! Microsoft Word for Windows documents, versions 1.x and 2.x (.DOC files that start with the bytes DB A5).
//!
//! What this reads comes from the public descriptions of Word 2's binary file ("Word for Windows 2.0 binary file
//! format" as circulated by Microsoft, wvWare's notes on the Word 2 file information block, and the Word 2 handling in
//! LibreOffice's Word import, which gives the property codes), read as descriptions and not copied, and from one real
//! Word 2.0 file (a fast-saved one with pictures), which fixed the details the descriptions leave open:
//! - The file information block (FIB) at the start: the magic 0xA5DB at 0, the version `nFib` at 2 (33 or 35 for Word 1.x,
//!   44 or 45 for 2.x), flags at 0x0A (bit 2 set when the file was fast-saved, bit 3 when it holds pictures), `fcMin`
//!   (where the text starts) at 0x18, `fcMac` (one past its end) at 0x1C, and the lengths of the main text, footnotes and
//!   headers in characters at 0x34, 0x38 and 0x3C. After that come (file offset 4 bytes, length 2 bytes) pairs for the
//!   tables: the style sheet at 0x5E, footnote references and texts at 0x64 and 0x6A, the
//!   tables that list the pages of character and paragraph formats at 0xA0 and 0xA6, and the piece table at 0x11E.
//! - Text is one byte a character in Windows' code page 1252: 0x0D ends a paragraph, 0x07 ends a table cell (and, in a
//!   paragraph marked as a row end, the row), 0x0B is a line break, 0x0C a page break, 0x01 a picture, 0x02 a footnote
//!   mark, 0x09 a tab, 0x1E a hard hyphen and 0x1F an optional one; 0x13, 0x14 and 0x15 open a field, split its
//!   instruction from its result, and close it.
//! - A fast-saved ("complex") file keeps its text in pieces that need not be in order or together: the piece table
//!   (a 0x02 byte, a 2-byte length, then character positions and 8-byte entries of flags, the file offset of the piece's
//!   first character and a property modifier) says where each is. This reader follows it; a plain file is one piece,
//!   `fcMin` to `fcMac`.
//! - Formats are in 512-byte pages: 4-byte file offsets for `crun + 1` runs, `crun` one-byte offsets (in words) to the
//!   run's record, and `crun` in the last byte. A character record is a length byte and then the leading bytes of the
//!   character properties (bit 0 of the first bold, bit 1 italic, bit 2 strike-out, bit 7 hidden). A paragraph record
//!   is a length in words, then the style number (`istd`), 6 bytes of line height information and a list of
//!   property codes with their operands, among them 5 (alignment: 0 left, 1 centre, 2 right, 3 justified), 24 (in a
//!   table) and 25 (the paragraph ends a row). The runs are counted in file offsets, which is why the text's file
//!   offset, not its place in the document, is looked up.
//!
//! Checked against one real Word 2.0 file (not kept) and files built from this description; Word 1.x files were only
//! built, never seen, so they are read as Medium. Underlining isn't found in the character records (the real file had
//! none), so it isn't carried over, and the notes say so. Headings are the paragraphs in the styles numbered 1 to 9,
//! as Word numbers its built-in "heading 1" to "heading 9"; the style sheet's names aren't read.
//!
//! Word 6 and 95 files and Word 97 to 2003 files are compound files (they start D0 CF 11 E0): `word_ole` reads those,
//! and `assemble` here, which makes the pages, serves both.

use super::{Align, Block, Builder, Confidence, Doc, Style};
use crate::i18n::{tf, tr};

const PAGE: usize = 512;
/// Most characters read, so that a damaged length can't make a huge document.
const MAX_CHARS: usize = 32 << 20;

fn word(bytes: &[u8], at: usize) -> usize {
    bytes.get(at..at + 2).map_or(0, |b| usize::from(u16::from_le_bytes([b[0], b[1]])))
}

fn long(bytes: &[u8], at: usize) -> usize {
    bytes.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

/// The numbers from the header that matter, once it looks right.
struct Fib {
    version: usize,
    flags: usize,
    fc_min: usize,
    fc_mac: usize,
}

fn fib(bytes: &[u8]) -> Option<Fib> {
    if bytes.len() < 0x40 || bytes[0] != 0xDB || bytes[1] != 0xA5 {
        return None;
    }
    let version = word(bytes, 2);
    if ![33, 35, 44, 45].contains(&version) {
        return None;
    }
    let (fc_min, fc_mac) = (long(bytes, 0x18), long(bytes, 0x1C));
    if fc_min < 0x40 || fc_min > fc_mac || fc_min >= bytes.len() {
        return None;
    }
    Some(Fib { version, flags: word(bytes, 0x0A), fc_min, fc_mac })
}

pub fn probe(bytes: &[u8]) -> Option<(Confidence, String)> {
    let f = fib(bytes)?;
    let fast = f.flags & 4 != 0;
    let (confidence, which) = if f.version >= 44 { (Confidence::High, "2") } else { (Confidence::Medium, "1") };
    Some((confidence, tf!("the bytes DB A5, version {} (Word {}.x for Windows), text from 0x{:X} to 0x{:X}{}", f.version, which, f.fc_min, f.fc_mac, if fast { tr(", fast-saved") } else { "" })))
}

/// A run of characters whose format is `data`: file offsets from `lo` up to but not including `hi`.
struct Span<'a> {
    lo: usize,
    hi: usize,
    data: &'a [u8],
}

/// Every run of the format pages that a table of page numbers (`fc`, `cb` in the header) lists.
fn spans<'a>(bytes: &'a [u8], table: usize, paragraphs: bool) -> Vec<Span<'a>> {
    let (at, cb) = (long(bytes, table), word(bytes, table + 4));
    let mut out = Vec::new();
    if cb < 10 || at.checked_add(cb).is_none_or(|e| e > bytes.len()) {
        return out;
    }
    let pages = (cb - 4) / 6;
    for i in 0..pages {
        let pn = word(bytes, at + 4 * (pages + 1) + 2 * i);
        let Some(page) = pn.checked_mul(PAGE).and_then(|s| bytes.get(s..s + PAGE)) else { continue };
        let runs = usize::from(page[PAGE - 1]);
        if 5 * runs + 4 > PAGE - 1 {
            continue;
        }
        for r in 0..runs {
            let lo = long(page, 4 * r);
            let hi = long(page, 4 * r + 4);
            let offset = usize::from(page[4 * (runs + 1) + r]) * 2;
            let data = if offset == 0 || offset >= PAGE - 1 {
                &[][..]
            } else if paragraphs {
                let n = usize::from(page[offset]) * 2;
                &page[offset + 1..(offset + 1 + n).min(PAGE - 1)]
            } else {
                let n = usize::from(page[offset]);
                &page[offset + 1..(offset + 1 + n).min(PAGE - 1)]
            };
            if lo < hi {
                out.push(Span { lo, hi, data });
            }
        }
    }
    out.sort_by_key(|s| s.lo);
    out
}

/// Finds the span holding a file offset as the offsets rise.
struct Walker<'a> {
    list: Vec<Span<'a>>,
    at: usize,
}

impl<'a> Walker<'a> {
    fn data(&mut self, fc: usize) -> &'a [u8] {
        // Pieces can go back in the file, so start again when we've gone past.
        if self.at >= self.list.len() || self.list[self.at].lo > fc {
            self.at = self.list.partition_point(|s| s.hi <= fc).min(self.list.len());
        }
        while self.at < self.list.len() && self.list[self.at].hi <= fc {
            self.at += 1;
        }
        match self.list.get(self.at) {
            Some(s) if s.lo <= fc => s.data,
            _ => &[],
        }
    }
}

/// How many operand bytes follow a paragraph property code, or None for one not known (which ends the list).
fn operand(code: u8, rest: &[u8]) -> Option<usize> {
    match code {
        2 | 4..=14 | 24 | 25 | 29 | 37 | 47 | 48 => Some(1),
        16..=22 | 26..=28 | 30..=36 | 38..=46 => Some(2),
        3 | 15 | 23 => rest.first().filter(|n| **n < 255).map(|n| usize::from(*n) + 1),
        _ => None,
    }
}

/// What a paragraph's properties say, as far as it's used.
#[derive(Default, Clone, Copy)]
pub(super) struct Pap {
    pub istd: u8,
    /// 0 left, 1 centre, 2 right, 3 justified.
    pub jc: u8,
    pub in_table: bool,
    pub row_end: bool,
}

fn pap(data: &[u8]) -> Pap {
    let mut p = Pap { istd: data.first().copied().unwrap_or(0), ..Pap::default() };
    let mut i = 7;
    while i < data.len() {
        let code = data[i];
        if code == 0 {
            // Padding to a whole number of words.
            i += 1;
            continue;
        }
        let Some(n) = operand(code, &data[i + 1..]) else {
            // Something not known: the codes up to here are the ones that matter, and they come in order.
            break;
        };
        let value = data.get(i + 1).copied().unwrap_or(0);
        match code {
            2 => p.istd = value,
            5 => p.jc = value,
            24 => p.in_table = value & 1 != 0,
            25 => p.row_end = value & 1 != 0,
            _ => {}
        }
        i += 1 + n;
    }
    p
}

/// The pieces of the text: (file offset, characters).
fn pieces(bytes: &[u8], fib: &Fib) -> Result<Vec<(usize, usize)>, String> {
    let plain = vec![(fib.fc_min, fib.fc_mac.min(bytes.len()) - fib.fc_min)];
    if fib.flags & 4 == 0 {
        return Ok(plain);
    }
    let (at, cb) = (long(bytes, 0x11E), word(bytes, 0x122));
    if cb == 0 || at.checked_add(cb).is_none_or(|e| e > bytes.len()) {
        return Err(tr("The piece table of this fast-saved file is missing or runs past its end.").to_string());
    }
    let clx = &bytes[at..at + cb];
    let mut p = 0;
    while p < clx.len() {
        match clx[p] {
            1 => p += 3 + word(clx, p + 1),
            2 => {
                let lcb = word(clx, p + 1);
                let plc = clx.get(p + 3..p + 3 + lcb).ok_or_else(|| tr("The piece table of this fast-saved file is cut short.").to_string())?;
                let n = lcb.saturating_sub(4) / 12;
                let mut out = Vec::new();
                for i in 0..n {
                    let (a, b) = (long(plc, 4 * i), long(plc, 4 * i + 4));
                    let fc = long(plc, 4 * (n + 1) + 8 * i + 2);
                    if b > a && fc < bytes.len() {
                        out.push((fc, (b - a).min(bytes.len() - fc)));
                    } else if b > a {
                        out.push((fc, 0));
                    }
                }
                return Ok(out);
            }
            _ => break,
        }
    }
    Err(tr("This fast-saved file has no piece table.").to_string())
}

/// Text split at paragraph ends, for footnotes and headers.
fn lines(text: &[(u8, usize)]) -> Vec<String> {
    let set = crate::charset::known("windows-1252");
    let mut out = vec![String::new()];
    for (c, _) in text {
        match c {
            0x0D => out.push(String::new()),
            0x20.. => out.last_mut().expect("never empty").push(crate::ansi_art::glyph(set, *c)),
            0x09 => out.last_mut().expect("never empty").push(' '),
            _ => {}
        }
    }
    out
}

/// One character of the main text, with what it looks like.
pub(super) struct Letter {
    /// Its code: those under 0x20 are Word's marks, the same in every version.
    pub code: u32,
    pub shown: char,
    /// Its place in the file (or in the document's own stream, in a compound file).
    pub at: usize,
    pub style: Style,
    pub hidden: bool,
    pub pap: Pap,
}

/// What goes round the main text.
#[derive(Default)]
pub(super) struct Story {
    pub footnotes: Vec<String>,
    pub headers: Vec<String>,
    /// How many bytes a character takes in the file.
    pub width: usize,
}

impl Story {
    fn label(&self, i: usize) -> String {
        (i + 1).to_string()
    }
}

/// Footnotes or headers as lines with something in them.
pub(super) fn said(lines: Vec<String>) -> Vec<String> {
    lines.into_iter().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect()
}

/// Makes the document's blocks from its main text: paragraphs, headings, tables, fields' results, notes' marks.
pub(super) fn assemble(doc: &mut Doc, main: impl Iterator<Item = Letter>, story: &Story) {
    let mut b = Builder { width: story.width, ..Builder::default() };
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut fields: Vec<bool> = Vec::new();
    let (mut pictures, mut field_seen, mut hidden, mut aligned, mut notes_seen) = (None, None, None, None, 0usize);
    let (mut table_seen, mut strikes, mut headings) = (None, None, None);
    for Letter { code: c, shown, at: fc, style: look, hidden: is_hidden, pap: ap } in main {
        let cur = b.blocks_so_far();
        // Fields: the instruction between 0x13 and 0x14 isn't shown, the result after it is.
        match c {
            0x13 => {
                fields.push(false);
                field_seen.get_or_insert((fc, cur));
                continue;
            }
            0x14 => {
                if let Some(top) = fields.last_mut() {
                    *top = true;
                }
                continue;
            }
            0x15 => {
                fields.pop();
                continue;
            }
            _ => {}
        }
        if fields.iter().any(|shown| !shown) {
            continue;
        }
        b.at = Some(fc);
        b.style = look;
        if look.strike {
            strikes.get_or_insert((fc, cur));
        }
        if is_hidden {
            hidden.get_or_insert((fc, cur));
        }
        let in_table = ap.in_table || c == 0x07;
        // Anything outside a table ends one that was being collected.
        if !in_table && (!rows.is_empty() || !row.is_empty()) {
            if !row.is_empty() {
                rows.push(std::mem::take(&mut row));
            }
            let width = rows.iter().map(Vec::len).max().unwrap_or(0);
            for r in &mut rows {
                r.resize(width, String::new());
            }
            // The first row of a table block is its column names, which the text and CSV outputs leave out; a
            // document's table has none, so an empty one stands in.
            let mut all = vec![vec![String::new(); width]];
            all.append(&mut rows);
            b.block(Block::Table(all));
        }
        if in_table {
            table_seen.get_or_insert((fc, cur));
            match c {
                0x07 => {
                    if ap.row_end {
                        if !cell.is_empty() {
                            row.push(std::mem::take(&mut cell).trim().to_string());
                        }
                        rows.push(std::mem::take(&mut row));
                    } else {
                        row.push(std::mem::take(&mut cell).trim().to_string());
                    }
                }
                0x0D | 0x0B => {
                    if !cell.is_empty() && !cell.ends_with(' ') {
                        cell.push(' ');
                    }
                }
                0x09 => cell.push(' '),
                0x1E => cell.push('-'),
                0x01 => {
                    pictures.get_or_insert((fc, cur));
                    cell.push_str("[picture]");
                }
                0x20.. => cell.push(shown),
                _ => {}
            }
            continue;
        }
        match c {
            0x0D => {
                b.align = if ap.jc == 1 { Align::Centre } else { Align::Left };
                if ap.jc >= 2 {
                    aligned.get_or_insert((fc, cur));
                }
                b.end_paragraph();
                if (1..=9).contains(&ap.istd)
                    && let Some(Block::Paragraph { runs, .. }) = b.blocks.last()
                {
                    let text: String = runs.iter().map(|r| r.text.as_str()).collect::<String>().trim().to_string();
                    if !text.is_empty() {
                        b.blocks.pop();
                        b.blocks.push(Block::Heading { level: ap.istd, text });
                        headings.get_or_insert((fc, cur));
                    }
                }
            }
            0x0B => b.end_paragraph(),
            0x0C => b.block(Block::PageBreak),
            0x09 => b.push('\t'),
            0x1E => b.push('-'),
            0x1F | 0x07 => {}
            0x01 => {
                pictures.get_or_insert((fc, cur));
                for ch in "[picture]".chars() {
                    b.push(ch);
                }
            }
            0x02 => {
                notes_seen += 1;
                let saved = b.style;
                b.style = Style { note: true, superscript: false, ..saved };
                for ch in story.label(notes_seen - 1).chars() {
                    b.push(ch);
                }
                b.style = saved;
            }
            0x20.. => b.push(shown),
            _ => {}
        }
    }
    // A table that ran to the end of the text.
    if !row.is_empty() {
        rows.push(row);
    }
    if !rows.is_empty() {
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        for r in &mut rows {
            r.resize(width, String::new());
        }
        let mut all = vec![vec![String::new(); width]];
        all.append(&mut rows);
        b.block(Block::Table(all));
    }
    let mut blocks = b.finish();
    // Footnotes go at the end, one to each paragraph of their text.
    for (i, text) in story.footnotes.iter().enumerate() {
        blocks.push(Block::Footnote { label: story.label(i), text: text.clone() });
    }
    let mut front: Vec<Block> = story.headers.iter().cloned().map(Block::Header).collect();
    let header_count = front.len();
    front.append(&mut blocks);
    doc.blocks = front;
    let shift = header_count;
    for (what, found) in [
        (tr("Pictures are shown as [picture]; their images aren't carried over."), pictures),
        (tr("Field instructions are left out and only their results shown."), field_seen),
        (tr("Hidden text is shown as ordinary text."), hidden),
        (tr("Right-aligned and justified paragraphs are shown left-aligned."), aligned),
        (tr("Struck-out text is shown struck out; other character effects aren't carried over."), strikes),
        (tr("Tables are shown as rows and columns of plain text; their widths and borders aren't carried over."), table_seen),
        (tr("Paragraphs in the styles numbered 1 to 9 are shown as headings of that level."), headings),
    ] {
        if let Some((at, block)) = found {
            doc.problem(at, block + shift, what.into(), false);
        }
    }
    if header_count > 0 {
        doc.notes.push(tr("The header and footer text is shown as headers; the file's tables of which is which aren't read.").into());
    }
}

pub fn read(bytes: &[u8]) -> Result<Doc, String> {
    let f = fib(bytes).ok_or_else(|| tr("This isn't a Word for Windows 1 or 2 file.").to_string())?;
    let mut doc = Doc { format: if f.version >= 44 { "Word 2 for Windows".into() } else { "Word 1 for Windows".into() }, ..Doc::default() };
    // The characters with the file offset each came from.
    let mut chars: Vec<(u8, usize)> = Vec::new();
    let (parts, plain_only) = match pieces(bytes, &f) {
        Ok(p) => (p, false),
        Err(why) => {
            // Better the text with no formats than nothing: the main text is still there from fcMin on.
            doc.problem(0x11E, 0, why, false);
            (vec![(f.fc_min, f.fc_mac.min(bytes.len()) - f.fc_min)], true)
        }
    };
    for (fc, n) in parts {
        for i in 0..n {
            if chars.len() >= MAX_CHARS {
                break;
            }
            if let Some(c) = bytes.get(fc + i) {
                chars.push((*c, fc + i));
            }
        }
    }
    let ccp = |at: usize| word(bytes, at) | (word(bytes, at + 2) << 16);
    let main_len = if ccp(0x34) > 0 && ccp(0x34) <= chars.len() { ccp(0x34) } else { chars.len() };
    let footnote_len = ccp(0x38).min(chars.len() - main_len);
    let header_len = ccp(0x3C).min(chars.len() - main_len - footnote_len);
    let (main, rest) = chars.split_at(main_len);
    let (footnotes, rest) = rest.split_at(footnote_len);
    let headers = &rest[..header_len];
    let extra = rest.len() - header_len;

    let (mut chp, mut pp) = if plain_only {
        (Walker { list: Vec::new(), at: 0 }, Walker { list: Vec::new(), at: 0 })
    } else {
        (Walker { list: spans(bytes, 0xA0, false), at: 0 }, Walker { list: spans(bytes, 0xA6, true), at: 0 })
    };
    let set = crate::charset::known("windows-1252");
    let story = Story { footnotes: said(lines(footnotes)), headers: said(lines(headers)), width: 1 };
    let letters = main.iter().map(|&(c, at)| {
        let flags = chp.data(at).first().copied().unwrap_or(0);
        let style = Style { bold: flags & 1 != 0, italic: flags & 2 != 0, strike: flags & 4 != 0, ..Style::default() };
        Letter { code: u32::from(c), shown: crate::ansi_art::glyph(set, c), at, style, hidden: flags & 0x80 != 0, pap: pap(pp.data(at)) }
    });
    assemble(&mut doc, letters, &story);
    if extra > 0 {
        doc.notes.push(tf!("{} characters of annotations or macros after the headers aren't shown.", extra));
    }
    if plain_only {
        doc.notes.push(tr("The text was read without its formats, because the file's tables couldn't be followed.").into());
    }
    doc.notes.push(tr("Underlining, fonts, sizes, colours, indents, tab stops, line spacing, sections and the pictures' images aren't carried over.").into());
    doc.notes.push(tr("The text is read in Windows' code page 1252.").into());
    if f.version < 44 {
        doc.notes.push(tr("Read as Word 2 is described; no real Word 1.x file was seen, so its details may differ.").into());
    }
    doc.problems.sort_by_key(|p| p.at);
    Ok(doc)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::legacy_docs::to_text;

    fn put(v: &mut [u8], at: usize, n: usize, width: usize) {
        v[at..at + width].copy_from_slice(&n.to_le_bytes()[..width]);
    }

    /// A format page: `runs` are (end offset, record bytes), the first run starting at `first`.
    fn fkp(first: usize, runs: &[(usize, Vec<u8>)], paragraphs: bool) -> Vec<u8> {
        let mut page = vec![0u8; PAGE];
        put(&mut page, 0, first, 4);
        let mut top = PAGE - 1;
        for (i, (end, rec)) in runs.iter().enumerate() {
            put(&mut page, 4 * (i + 1), *end, 4);
            let mut rec = rec.clone();
            if paragraphs && rec.len() % 2 == 1 {
                rec.push(0);
            }
            let cb = if paragraphs { rec.len() / 2 } else { rec.len() };
            let start = (top - 1 - rec.len()) & !1;
            page[start] = cb as u8;
            page[start + 1..start + 1 + rec.len()].copy_from_slice(&rec);
            page[4 * (runs.len() + 1) + i] = (start / 2) as u8;
            top = start;
        }
        page[PAGE - 1] = runs.len() as u8;
        page
    }

    /// A paragraph record: style, six bytes of line height, then the property codes.
    fn pap_rec(istd: u8, codes: &[u8]) -> Vec<u8> {
        let mut r = vec![istd, 0, 0, 0, 0, 0, 0];
        r.extend_from_slice(codes);
        r
    }

    /// The text of the test document in logical order, as (text, paragraph codes, style) per paragraph, and the
    /// character formats as (text, first byte).
    fn paragraphs() -> Vec<(&'static [u8], Vec<u8>, u8)> {
        let cell = vec![24, 1];
        let row = vec![24, 1, 25, 1];
        vec![
            (b"Title\r", vec![], 1),
            (b"Hello world caf\xE9\r", vec![], 0),
            (b"Mid\r", vec![5, 1], 0),
            (b"a\x07", cell.clone(), 0),
            (b"b\x07", cell.clone(), 0),
            (b"\x07", row.clone(), 0),
            (b"c\x07", cell.clone(), 0),
            (b"d\x07", cell, 0),
            (b"\x07", row, 0),
            (b"End\x0c\r", vec![], 0),
        ]
    }

    fn chars() -> Vec<(&'static [u8], u8)> {
        vec![(b"Title\r", 1), (b"Hello ", 0), (b"world", 2), (b" caf\xE9\r", 0), (b"Mid\r", 0), (b"a\x07b\x07\x07c\x07d\x07\x07", 0), (b"End\x0c\r", 0)]
    }

    /// A Word 2 file. With `fast` the text is in two pieces stored in the opposite order (the later part first),
    /// and the table that lists them says so; a plain file keeps it in one run.
    pub fn build(fast: bool) -> Vec<u8> {
        let all: Vec<u8> = paragraphs().iter().flat_map(|p| p.0.iter().copied()).collect();
        let split = 18; // inside the second paragraph's text, so a paragraph straddles the pieces
        let (a, b) = all.split_at(split);
        let mut f = vec![0u8; 0x180];
        f[0] = 0xDB;
        f[1] = 0xA5;
        put(&mut f, 2, 45, 2);
        put(&mut f, 0x0A, if fast { 0x1C } else { 0x18 }, 2);
        put(&mut f, 0x18, 0x180, 4);
        put(&mut f, 0x1C, 0x180 + all.len(), 4);
        put(&mut f, 0x34, all.len(), 4);
        // fc of a piece: file order is b then a for a fast file.
        let (fc_a, fc_b) = if fast { (0x180 + b.len(), 0x180) } else { (0x180, 0x180 + split) };
        if fast {
            f.extend_from_slice(b);
            f.extend_from_slice(a);
        } else {
            f.extend_from_slice(&all);
        }
        f.resize(f.len().div_ceil(PAGE) * PAGE, 0);
        // Formats are counted in file offsets, so a run is by where the text is stored.
        let fc_of = |logical: usize| if logical < split { fc_a + logical } else { fc_b + logical - split };
        let mut at = 0;
        let mut chp_runs = Vec::new();
        for (text, bold_italic) in chars() {
            at += text.len();
            // A run that crosses the pieces is two runs in the file.
            if at > split && at - text.len() < split {
                chp_runs.push((fc_a + split, vec![bold_italic]));
                chp_runs.push((fc_b + at - split, vec![bold_italic]));
            } else {
                chp_runs.push((fc_of(at - 1) + 1, vec![bold_italic]));
            }
        }
        let mut pap_runs = Vec::new();
        let mut at = 0;
        for (text, codes, istd) in paragraphs() {
            at += text.len();
            if at > split && at - text.len() < split {
                pap_runs.push((fc_a + split, pap_rec(istd, &codes)));
                pap_runs.push((fc_b + at - split, pap_rec(istd, &codes)));
            } else {
                pap_runs.push((fc_of(at - 1) + 1, pap_rec(istd, &codes)));
            }
        }
        // Runs must rise in the file; for the fast file's pieces that means a before b is reordered.
        let fix = |mut runs: Vec<(usize, Vec<u8>)>| {
            runs.sort_by_key(|r| r.0);
            runs.dedup_by_key(|r| r.0);
            runs
        };
        let (chp_runs, pap_runs) = (fix(chp_runs), fix(pap_runs));
        let (chp_pn, pap_pn) = (f.len() / PAGE, f.len() / PAGE + 1);
        f.extend(fkp(0x180, &chp_runs, false));
        f.extend(fkp(0x180, &pap_runs, true));
        // The page tables: file offsets of the pages' first characters, then the page numbers.
        let bte = |pn: usize, end: usize| {
            let mut t = vec![0u8; 10];
            put(&mut t, 0, 0x180, 4);
            put(&mut t, 4, end, 4);
            put(&mut t, 8, pn, 2);
            t
        };
        let end = 0x180 + all.len();
        let at = f.len();
        f.extend(bte(chp_pn, end));
        put(&mut f, 0xA0, at, 4);
        put(&mut f, 0xA4, 10, 2);
        let at = f.len();
        f.extend(bte(pap_pn, end));
        put(&mut f, 0xA6, at, 4);
        put(&mut f, 0xAA, 10, 2);
        if fast {
            // A piece table: logical order a (stored second) then b (stored first).
            let mut plc = vec![0u8; 12 + 16];
            put(&mut plc, 4, split, 4);
            put(&mut plc, 8, all.len(), 4);
            put(&mut plc, 14, fc_a, 4);
            put(&mut plc, 22, fc_b, 4);
            let mut clx = vec![2u8, 0, 0];
            put(&mut clx, 1, plc.len(), 2);
            clx.extend(plc);
            let at = f.len();
            f.extend(&clx);
            put(&mut f, 0x11E, at, 4);
            put(&mut f, 0x122, clx.len(), 2);
        }
        f
    }

    fn check(doc: &Doc) {
        assert_eq!(to_text(doc), "Title\nHello world caf\u{E9}\nMid\na\tb\nc\td\nEnd\n\u{C}\n", "{:?}", doc.blocks);
        assert_eq!(doc.blocks[0], Block::Heading { level: 1, text: "Title".into() });
        let Block::Paragraph { runs, .. } = &doc.blocks[1] else { panic!("{:?}", doc.blocks[1]) };
        assert!(runs.iter().any(|r| r.text == "world" && r.style.italic && !r.style.bold), "{runs:?}");
        let Block::Paragraph { align, .. } = &doc.blocks[2] else { panic!() };
        assert_eq!(*align, Align::Centre);
        let Block::Table(rows) = &doc.blocks[3] else { panic!("{:?}", doc.blocks[3]) };
        assert_eq!(rows[1..], [vec!["a".to_string(), "b".into()], vec!["c".into(), "d".into()]]);
        assert!(doc.notes.iter().any(|n| n.contains("Underlining")));
    }

    #[test]
    fn a_plain_file_reads_with_formats_and_a_table() {
        let bytes = build(false);
        let (confidence, why) = probe(&bytes).unwrap();
        assert_eq!(confidence, Confidence::High, "{why}");
        check(&read(&bytes).unwrap());
    }

    #[test]
    fn a_fast_saved_file_follows_its_pieces() {
        let bytes = build(true);
        assert!(probe(&bytes).unwrap().1.contains("fast-saved"));
        // Read straight through, the text would be in the wrong order.
        check(&read(&bytes).unwrap());
    }

    #[test]
    fn fields_pictures_and_footnotes() {
        let mut text = b"See \x13 PAGE \x14page 3\x15 now\x01 and\x02.\r".to_vec();
        let main_len = text.len();
        text.extend_from_slice(b"One\rTwo\r");
        let mut f = vec![0u8; 0x180];
        f[..4].copy_from_slice(&[0xDB, 0xA5, 33, 0]);
        put(&mut f, 0x18, 0x180, 4);
        put(&mut f, 0x1C, 0x180 + text.len(), 4);
        put(&mut f, 0x34, main_len, 4);
        put(&mut f, 0x38, 8, 4);
        f.extend(&text);
        let (confidence, _) = probe(&f).unwrap();
        assert_eq!(confidence, Confidence::Medium);
        let doc = read(&f).unwrap();
        let t = to_text(&doc);
        assert!(t.starts_with("See page 3 now[picture] and[1].\n"), "{t:?}");
        assert!(t.contains("[1] One\n[2] Two\n"), "{t:?}");
        assert!(doc.notes.iter().any(|n| n.contains("Field instructions")));
        assert!(doc.notes.iter().any(|n| n.contains("no real Word 1.x")));
    }

    #[test]
    fn other_files_are_not_claimed() {
        assert!(probe(b"Just text").is_none());
        assert!(probe(&[0xDB, 0xA5]).is_none());
        let mut bad = build(false);
        bad[2] = 99;
        assert!(probe(&bad).is_none() && read(&bad).is_err());
        assert!(probe(&[0xD0, 0xCF, 0x11, 0xE0, 0, 0, 0, 0]).is_none());
    }

    #[test]
    fn truncations_and_damage_never_panic() {
        for fast in [false, true] {
            let bytes = build(fast);
            for n in 0..bytes.len() {
                let _ = probe(&bytes[..n]);
                let _ = read(&bytes[..n]);
            }
            let mut x: u32 = 99;
            for round in 0..600 {
                let mut junk = bytes.clone();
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

    /// The person's own Word 2.0 file, named by LIMONITER_WINWORD_SAMPLE: fast-saved, with pictures.
    #[test]
    #[ignore = "needs the person's own Word 2.0 file"]
    fn the_real_word_2_file_reads() {
        let Some(path) = std::env::var_os("LIMONITER_WINWORD_SAMPLE") else { return };
        let Ok(bytes) = std::fs::read(path) else { return };
        assert_eq!(probe(&bytes).unwrap().0, Confidence::High);
        let doc = read(&bytes).unwrap();
        let paragraphs = doc.blocks.iter().filter(|b| matches!(b, Block::Paragraph { .. } | Block::Heading { .. })).count();
        let tables = doc.blocks.iter().filter(|b| matches!(b, Block::Table(_))).count();
        let cells: usize = doc.blocks.iter().map(|b| if let Block::Table(r) = b { r.iter().skip(1).map(Vec::len).sum() } else { 0 }).sum();
        let rows: usize = doc.blocks.iter().map(|b| if let Block::Table(r) = b { r.len() - 1 } else { 0 }).sum();
        eprintln!("paragraphs {paragraphs}, tables {tables}, rows {rows}, cells {cells}");
        let kinds: String = doc.blocks.iter().take(60).map(|b| match b { Block::Paragraph { .. } => 'p', Block::Heading { .. } => 'h', Block::Table(r) => char::from(b'0' + r.len().min(9) as u8), _ => '?' }).collect();
        eprintln!("{kinds}");
        for n in 0..bytes.len().min(4000) {
            let _ = read(&bytes[..n]);
        }
        assert!(paragraphs + rows >= 100, "{paragraphs} paragraphs");
        assert!(tables >= 1);
    }
}
