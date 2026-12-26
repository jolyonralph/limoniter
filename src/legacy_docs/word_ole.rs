//! Microsoft Word documents kept in compound files: Word 6 and 95, and Word 97 to 2003 (`.doc`).
//!
//! The text and its formats are in the stream `WordDocument`, which starts with a header (the file information block):
//! - Word 6 and 95 (the bytes DC A5, version 101 to 105) keep everything in that stream, one byte a character. A
//!   fast-saved document's text is in pieces, listed at 0x160; otherwise it runs from `fcMin` to `fcMac`.
//! - Word 97 and later (EC A5, version 193 up) keep the tables in a second stream, `0Table` or `1Table` as a flag says,
//!   and always list the text's pieces, each either two bytes a character or one (code page 1252).
//!
//! Formats are in pages of 512 bytes, as Word 2's are (see `word_win`), with longer entries, and property codes of one
//! byte before Word 97 and two after, where the top three bits say how long what follows is. Written from Microsoft's
//! published descriptions ([MS-DOC], and "Microsoft Word 6.0 Binary File Format"), and checked against real files.
//!
//! Headings are the paragraphs in the styles numbered 1 to 9, Word's own "heading 1" to "heading 9". What a style itself
//! says (a bold style, a centred one) isn't looked up: only what was set on the text.

use super::word_win::{Letter, Pap, Story, assemble, said};
use super::{Confidence, Doc, Style};
use crate::compound::Compound;
use crate::i18n::{tf, tr};

const PAGE: usize = 512;
const MAX_CHARS: usize = 32 << 20;

fn word(bytes: &[u8], at: usize) -> usize {
    bytes.get(at..at + 2).map_or(0, |b| usize::from(u16::from_le_bytes([b[0], b[1]])))
}

fn long(bytes: &[u8], at: usize) -> usize {
    bytes.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

/// A table of the file, from the place and length the header gives at `at`.
fn table<'a>(header: &[u8], at: usize, from: &'a [u8]) -> &'a [u8] {
    let (start, len) = (long(header, at), long(header, at + 4));
    start.checked_add(len).and_then(|end| from.get(start..end)).unwrap_or(&[])
}

fn version_words(version: usize) -> &'static str {
    match version {
        101..=103 => "Word 6",
        104 | 105 => "Word 95",
        0..=192 => "Word 6",
        193 => "Word 97",
        217 => "Word 2000",
        257 => "Word 2002",
        _ => "Word 97 to 2003",
    }
}

/// The header's magic and version, if it's one of these: whether it's Word 97 or later, and the version.
fn header(main: &[u8]) -> Option<(bool, usize)> {
    let version = word(main, 2);
    match word(main, 0) {
        0xA5DC if (100..193).contains(&version) && main.len() > 0x168 => Some((false, version)),
        0xA5EC if version >= 193 && main.len() > 0x1AA => Some((true, version)),
        _ => None,
    }
}

pub fn probe(bytes: &[u8]) -> Option<(Confidence, String)> {
    let main = Compound::open(bytes)?.stream("WordDocument")?;
    let (_, version) = header(&main)?;
    let fast = word(&main, 0x0A) & 4 != 0;
    Some((Confidence::High, tf!("a compound file with a WordDocument inside, version {} ({}){}", version, version_words(version), if fast { tr(", fast-saved") } else { "" })))
}

/// A stretch of the text in the file: where, how many characters, and whether they're two bytes each.
struct Piece {
    at: usize,
    count: usize,
    wide: bool,
}

fn pieces(clx: &[u8], new: bool) -> Option<Vec<Piece>> {
    let mut p = 0;
    while p < clx.len() {
        match clx[p] {
            1 => p += 3 + word(clx, p + 1),
            2 => {
                let plc = clx.get(p + 5..)?;
                let plc = &plc[..long(clx, p + 1).min(plc.len())];
                let n = plc.len().saturating_sub(4) / 12;
                return Some(
                    (0..n)
                        .filter_map(|i| {
                            let count = long(plc, 4 * i + 4).checked_sub(long(plc, 4 * i))?;
                            let fc = long(plc, 4 * (n + 1) + 8 * i + 2);
                            // Word 97 marks a piece of one byte a character, whose place is then given doubled.
                            Some(if !new {
                                Piece { at: fc, count, wide: false }
                            } else if fc & 0x4000_0000 != 0 {
                                Piece { at: (fc & 0x3FFF_FFFF) / 2, count, wide: false }
                            } else {
                                Piece { at: fc & 0x3FFF_FFFF, count, wide: true }
                            })
                        })
                        .collect(),
                );
            }
            _ => return None,
        }
    }
    None
}

/// The text between two file offsets has this format.
struct Span<T> {
    lo: usize,
    hi: usize,
    what: T,
}

/// Every run of the format pages that `list` (file offsets, then page numbers) names, each record turned into what it
/// says by `make`.
fn spans<T>(main: &[u8], list: &[u8], new: bool, paragraphs: bool, make: impl Fn(&[u8]) -> T) -> Vec<Span<T>> {
    let mut out = Vec::new();
    let number = if new { 4 } else { 2 };
    let pages = list.len().saturating_sub(4) / (4 + number);
    // Each run's entry: a one-byte offset, in words, and for a paragraph its height too.
    let step = if !paragraphs { 1 } else if new { 13 } else { 7 };
    for i in 0..pages {
        let at = 4 * (pages + 1) + number * i;
        let page = if new { long(list, at) & 0x3F_FFFF } else { word(list, at) };
        let Some(page) = page.checked_mul(PAGE).and_then(|s| main.get(s..s + PAGE)) else { continue };
        let runs = usize::from(page[PAGE - 1]);
        if 4 * (runs + 1) + step * runs > PAGE - 1 {
            continue;
        }
        for r in 0..runs {
            let (lo, hi) = (long(page, 4 * r), long(page, 4 * r + 4));
            let offset = usize::from(page[4 * (runs + 1) + step * r]) * 2;
            let data = if offset == 0 || offset >= PAGE - 2 {
                &[][..]
            } else {
                // A paragraph's length is in words; Word 97 counts the length byte in with them, or, when that would be
                // odd, leaves it 0 and gives it in the byte after.
                let first = usize::from(page[offset]);
                let (from, len) = match (paragraphs, new) {
                    (false, _) => (offset + 1, first),
                    (true, false) => (offset + 1, first * 2),
                    (true, true) if first == 0 => (offset + 2, usize::from(page[offset + 1]) * 2),
                    (true, true) => (offset + 1, first * 2 - 1),
                };
                &page[from.min(PAGE - 1)..(from + len).min(PAGE - 1)]
            };
            if lo < hi {
                out.push(Span { lo, hi, what: make(data) });
            }
        }
    }
    out.sort_by_key(|s| s.lo);
    out
}

/// Finds what's said of a file offset; pieces can go back in the file, but mostly the offsets rise.
struct Walker<T> {
    list: Vec<Span<T>>,
    at: usize,
}

impl<T: Copy + Default> Walker<T> {
    fn at(&mut self, fc: usize) -> T {
        if self.list.get(self.at).is_none_or(|s| fc < s.lo || fc >= s.hi) {
            self.at = self.list.partition_point(|s| s.hi <= fc);
        }
        self.list.get(self.at).filter(|s| s.lo <= fc && fc < s.hi).map(|s| s.what).unwrap_or_default()
    }
}

/// How many bytes follow a one-byte property code, before Word 97.
fn old_operand(code: u8, rest: &[u8]) -> usize {
    match code {
        2 | 16..=19 | 21 | 22 | 26..=28 | 30..=36 | 38..=43 | 45..=49 | 69 | 72 | 80 | 93 | 96 | 97 | 99..=101 | 105..=107 | 109 | 110 => 2,
        121..=124 | 140 | 141 | 144 | 145 | 148 | 149 | 154..=157 | 160 | 161 | 164..=171 | 182..=184 | 189 | 195 | 197 | 198 => 2,
        3 | 12 | 15 | 23 | 81 | 103 | 108 | 188 | 190 | 191 => 1 + usize::from(rest.first().copied().unwrap_or(0)),
        20 | 70 | 74 | 192 | 194 | 196 | 200 => 4,
        68 | 193 | 199 => 5,
        73 | 95 | 136 | 137 => 3,
        120 | 187 => 12,
        _ => 1,
    }
}

/// How many bytes follow a two-byte property code, from Word 97: its top three bits say.
fn new_operand(code: usize, rest: &[u8]) -> usize {
    match code >> 13 {
        0 | 1 => 1,
        2 | 4 | 5 => 2,
        3 => 4,
        7 => 3,
        // The table definitions' own length takes two bytes, and counts one of them.
        _ if code == 0xD608 || code == 0xD606 => 1 + word(rest, 0),
        _ => 1 + usize::from(rest.first().copied().unwrap_or(0)),
    }
}

/// Goes through a list of property codes, giving each with its operand.
fn properties(data: &[u8], new: bool, mut each: impl FnMut(usize, &[u8])) {
    let mut i = 0;
    while i < data.len() {
        let code = if new { word(data, i) } else { usize::from(data[i]) };
        let from = i + if new { 2 } else { 1 };
        // A 0 only pads the list.
        if code == 0 || from >= data.len() {
            i = from;
            continue;
        }
        let rest = &data[from..];
        let len = if new { new_operand(code, rest) } else { old_operand(code as u8, rest) };
        each(code, &rest[..len.min(rest.len())]);
        i = from + len;
    }
}

fn paragraph(data: &[u8], new: bool) -> Pap {
    let mut p = Pap { istd: word(data, 0).min(255) as u8, ..Pap::default() };
    properties(data.get(2..).unwrap_or(&[]), new, |code, operand| {
        let value = operand.first().copied().unwrap_or(0);
        match (new, code) {
            (false, 2) | (true, 0x4600) => p.istd = word(operand, 0).min(255) as u8,
            (false, 5) | (true, 0x2403 | 0x2461) => p.jc = value,
            (false, 24) | (true, 0x2416) => p.in_table = value != 0,
            (false, 25) | (true, 0x2417) => p.row_end = value != 0,
            _ => {}
        }
    });
    p
}

#[derive(Default, Clone, Copy)]
struct Look {
    style: Style,
    hidden: bool,
    /// A character that stands for something else, such as a picture; as text it's only a mark.
    special: bool,
}

fn look(data: &[u8], new: bool) -> Look {
    let mut l = Look::default();
    properties(data, new, |code, operand| {
        // 1 is on, 0x80 "as the style" and 0x81 "not as the style", which mostly isn't bold or italic itself.
        let value = operand.first().copied().unwrap_or(0);
        let on = value & 1 != 0;
        match (new, code) {
            (false, 85) | (true, 0x0835) => l.style.bold = on,
            (false, 86) | (true, 0x0836) => l.style.italic = on,
            (false, 87) | (true, 0x0837) => l.style.strike = on,
            (false, 92) | (true, 0x083C) => l.hidden = on,
            (false, 94) | (true, 0x2A3E) => l.style.underline = value != 0,
            (false, 104) | (true, 0x2A48) => {
                l.style.superscript = value == 1;
                l.style.subscript = value == 2;
            }
            (false, 117) | (true, 0x0855) => l.special = on,
            _ => {}
        }
    });
    l
}

/// One character read: its code, the character shown for it, and where it was.
type Read = (u16, char, usize);

fn lines(text: &[Read]) -> Vec<String> {
    let mut out = vec![String::new()];
    // A field's instruction (between its first two marks) isn't shown, only its result.
    let mut fields: Vec<bool> = Vec::new();
    for (code, shown, _) in text {
        match code {
            0x13 => fields.push(false),
            0x14 => fields.iter_mut().last().into_iter().for_each(|shown| *shown = true),
            0x15 => drop(fields.pop()),
            _ => {}
        }
        if fields.contains(&false) {
            continue;
        }
        match code {
            0x0D => out.push(String::new()),
            0x07 | 0x09 | 0x0B => out.last_mut().expect("never empty").push(' '),
            0x20.. => out.last_mut().expect("never empty").push(*shown),
            _ => {}
        }
    }
    out
}

/// Footnotes: each starts with its mark (code 2), however many paragraphs it runs to.
fn notes(text: &[Read]) -> Vec<String> {
    if !text.iter().any(|(code, ..)| *code == 2) {
        return said(lines(text));
    }
    text.split(|(code, ..)| *code == 2).skip(1).map(|note| said(lines(note)).join(" ")).collect()
}

pub fn read(bytes: &[u8]) -> Result<Doc, String> {
    let not_one = || tr("This isn't a Word 6 to 2003 document.").to_string();
    let file = Compound::open(bytes).ok_or_else(not_one)?;
    let main = file.stream("WordDocument").ok_or_else(not_one)?;
    let (new, version) = header(&main).ok_or_else(not_one)?;
    let flags = word(&main, 0x0A);
    if flags & 0x100 != 0 {
        return Err(tr("This document has a password, and can't be read without it.").into());
    }
    let mut doc = Doc { format: version_words(version).into(), ..Doc::default() };
    let tables = if new { file.stream(if flags & 0x200 != 0 { "1Table" } else { "0Table" }).unwrap_or_default() } else { Vec::new() };
    // Where the header keeps things: the lengths of the main text, footnotes, headers, macros, comments and endnotes; and
    // the places of the character formats' and the paragraph formats' pages, and the pieces.
    let (lengths, chp_at, pap_at, clx_at) = if new { (0x4C, 0xFA, 0x102, 0x1A2) } else { (0x34, 0xB8, 0xC0, 0x160) };
    let from: &[u8] = if new { &tables } else { &main };
    let (fc_min, fc_mac) = (long(&main, 0x18), long(&main, 0x1C).min(main.len()));
    let plain = || vec![Piece { at: fc_min, count: fc_mac.saturating_sub(fc_min), wide: false }];
    let list = if new || flags & 4 != 0 { pieces(table(&main, clx_at, from), new) } else { Some(plain()) };
    let list = list.unwrap_or_else(|| {
        // Better the text as it lies in the file than nothing.
        doc.problem(clx_at, 0, tr("The table of the text's pieces is missing or damaged, so the text is shown as it lies in the file and may be out of order.").into(), false);
        plain()
    });

    let set = crate::charset::known("windows-1252");
    let mut text: Vec<Read> = Vec::new();
    for piece in &list {
        let width = if piece.wide { 2 } else { 1 };
        // A piece that runs past the end of a damaged file stops there.
        for i in 0..piece.count.min((main.len().saturating_sub(piece.at)) / width).min(MAX_CHARS - text.len()) {
            let at = piece.at + i * width;
            if !piece.wide {
                let c = main[at];
                text.push((u16::from(c), crate::ansi_art::glyph(set, c), at));
                continue;
            }
            let c = word(&main, at) as u16;
            let shown = match c {
                0xD800..=0xDBFF => char::decode_utf16([c, word(&main, at + 2) as u16]).next().and_then(Result::ok).unwrap_or('\u{FFFD}'),
                // The second half of a pair: its character is already there, and this keeps the count.
                0xDC00..=0xDFFF => '\0',
                // Letters of the Symbol and Wingdings fonts are kept in the private area; most are bullets.
                0xF000..=0xF0FF => '\u{2022}',
                _ => char::from_u32(u32::from(c)).unwrap_or('\u{FFFD}'),
            };
            text.push((c, shown, at));
        }
    }
    let count = |i: usize| long(&main, lengths + 4 * i);
    let main_len = if (1..=text.len()).contains(&count(0)) { count(0) } else { text.len() };
    let mut rest = &text[main_len..];
    let mut take = |n: usize| {
        let (part, after) = rest.split_at(n.min(rest.len()));
        rest = after;
        part
    };
    // The order in the file: footnotes, headers, macros, comments, endnotes, then text boxes.
    let (footnotes, headers, macros, comments, endnotes) = (take(count(1)), take(count(2)), take(count(3)), take(count(4)), take(count(5)));
    let boxes = rest.len().saturating_sub(1);
    // Each section has its own copies of the headers and footers, usually the same.
    let mut header_lines = said(lines(headers));
    let mut seen = std::collections::HashSet::new();
    header_lines.retain(|l| seen.insert(l.clone()));
    let mut footnotes = notes(footnotes);
    let had_endnotes = !endnotes.is_empty();
    footnotes.extend(notes(endnotes));
    let wide = list.iter().any(|p| p.wide);
    let story = Story { footnotes, headers: header_lines, width: if wide { 2 } else { 1 } };

    let mut chp = Walker { list: spans(&main, table(&main, chp_at, from), new, false, |d| look(d, new)), at: 0 };
    let mut pp = Walker { list: spans(&main, table(&main, pap_at, from), new, true, |d| paragraph(d, new)), at: 0 };
    let formats = !pp.list.is_empty();
    // A paragraph is as its end mark says: in a fast-saved document its words can lie among another's.
    let body = &text[..main_len];
    let (mut end, mut pap) = (0, Pap::default());
    let letters = body.iter().enumerate().filter(|(_, (_, shown, _))| *shown != '\0' || !wide).map(|(i, &(code, shown, at))| {
        if i >= end {
            let mark = body[i..].iter().position(|(c, ..)| matches!(c, 0x07 | 0x0C | 0x0D)).map_or(body.len() - 1, |n| i + n);
            pap = pp.at(body[mark].2);
            end = mark + 1;
        }
        let l = chp.at(at);
        // An ordinary letter made to stand for something (a symbol from another font) is shown as a bullet.
        let shown = if l.special && code == 0x28 { '\u{2022}' } else { shown };
        // Word 97's drawings float over the text, and their mark (8) isn't shown.
        Letter { code: u32::from(code), shown, at, style: l.style, hidden: l.hidden, pap }
    });
    assemble(&mut doc, letters, &story);
    if !formats {
        doc.notes.push(tr("The text was read without its formats, because the file's tables couldn't be followed.").into());
    }
    if had_endnotes {
        doc.notes.push(tr("Endnotes are shown after the footnotes; where a document has both, their numbers may not match their marks.").into());
    }
    let left = macros.len() + comments.len() + boxes;
    if left > 0 {
        doc.notes.push(tf!("{} characters of comments and text boxes aren't shown.", left));
    }
    doc.notes.push(tr("Fonts, sizes, colours, indents, tab stops, line spacing, automatic numbers and bullets, what a style itself sets, and the pictures' images aren't carried over.").into());
    Ok(doc)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::compound;
    use crate::legacy_docs::{Align, Block, to_text};

    fn put(v: &mut [u8], at: usize, n: usize, width: usize) {
        v[at..at + width].copy_from_slice(&n.to_le_bytes()[..width]);
    }

    /// A page of formats from runs of (first place, one past the last, record).
    fn page(runs: &[(usize, usize, Vec<u8>)], new: bool, paragraphs: bool) -> Vec<u8> {
        let mut page = vec![0u8; PAGE];
        let step = if !paragraphs { 1 } else if new { 13 } else { 7 };
        let mut top = PAGE - 2;
        for (i, (lo, hi, rec)) in runs.iter().enumerate() {
            put(&mut page, 4 * i, *lo, 4);
            put(&mut page, 4 * i + 4, *hi, 4);
            let mut rec = rec.clone();
            let mut bytes = Vec::new();
            match (paragraphs, new) {
                (false, _) => bytes.push(rec.len() as u8),
                (true, false) => {
                    rec.resize(rec.len().next_multiple_of(2), 0);
                    bytes.push((rec.len() / 2) as u8);
                }
                (true, true) if rec.len() % 2 == 1 => bytes.push(rec.len().div_ceil(2) as u8),
                (true, true) => bytes.extend([0, (rec.len() / 2) as u8]),
            }
            bytes.extend(rec);
            top = (top - bytes.len()) & !1;
            page[top..top + bytes.len()].copy_from_slice(&bytes);
            page[4 * (runs.len() + 1) + step * i] = (top / 2) as u8;
        }
        page[PAGE - 1] = runs.len() as u8;
        page
    }

    /// A stretch of characters: its place, one past it, its paragraph's properties and its own.
    type Stretch = (usize, usize, Vec<u8>, Vec<u8>);

    /// A document with a heading, bold and struck-out words, a centred line, a field, a table, a footnote and a header
    /// whose page number is a field. In two pieces kept back to front, unless it's Word 95's and not fast-saved.
    pub fn sample(new: bool, fast: bool) -> Vec<u8> {
        let code = |old: u8, new_code: u16, value: u8| if new { [&new_code.to_le_bytes()[..], &[value]].concat() } else { vec![old, value] };
        let (cell, end) = (code(24, 0x2416, 1), [code(24, 0x2416, 1), code(25, 0x2417, 1)].concat());
        let paragraphs: [(&str, u16, Vec<u8>); 13] = [
            ("Title\r", 1, vec![]),
            ("Hello world caf\u{E9}\u{2} \u{13} DATE \u{14}1999\u{15}\r", 0, vec![]),
            ("Middle\r", 0, code(5, 0x2403, 1)),
            ("a\u{7}", 0, cell.clone()),
            ("bee\u{7}", 0, cell.clone()),
            ("\u{7}", 0, end.clone()),
            ("c\u{7}", 0, cell.clone()),
            ("d\u{7}", 0, cell),
            ("\u{7}", 0, end),
            ("Last\r", 0, vec![]),
            ("\u{2} The note.\r", 0, vec![]),
            ("Page \u{13} PAGE \u{14}7\u{15}\r", 0, vec![]),
            ("\r", 0, vec![]),
        ];
        // Each character, its paragraph's properties, and its own.
        let mut text: Vec<(char, Vec<u8>, Vec<u8>)> = Vec::new();
        for (words, style, codes) in &paragraphs {
            for (i, c) in words.chars().enumerate() {
                let look = match (*words, i) {
                    (w, 0..=4) if w.starts_with("Hello") => code(85, 0x0835, 1),
                    (w, 6..=10) if w.starts_with("Hello") => code(87, 0x0837, 1),
                    _ => vec![],
                };
                text.push((c, [&style.to_le_bytes()[..], codes].concat(), look));
            }
        }
        // The second piece starts inside "bee", whose first letters are said to be in no table.
        let split = text.iter().position(|(c, ..)| *c == 'b').unwrap() + 2;
        for (_, pap, _) in &mut text[split - 2..split] {
            *pap = vec![0, 0];
        }
        let pieces: Vec<(usize, usize, bool)> = if fast || new { vec![(split, text.len(), false), (0, split, new)] } else { vec![(0, text.len(), false)] };
        let mut main = vec![0u8; 0x400];
        let (mut runs, mut places) = (Vec::new(), Vec::new());
        for (from, to, wide) in &pieces {
            places.push(main.len());
            for (c, pap, look) in &text[*from..*to] {
                let lo = main.len();
                if *wide { main.extend((*c as u16).to_le_bytes()) } else { main.push(*c as u8) }
                runs.push((lo, main.len(), pap.clone(), look.clone()));
            }
        }
        let text_end = main.len();
        let joined = |which: fn(&Stretch) -> &Vec<u8>| {
            let mut out: Vec<(usize, usize, Vec<u8>)> = Vec::new();
            for run in &runs {
                match out.last_mut() {
                    Some(last) if last.2 == *which(run) => last.1 = run.1,
                    _ => out.push((run.0, run.1, which(run).clone())),
                }
            }
            out
        };
        main.resize(main.len().next_multiple_of(PAGE), 0);
        let first_page = main.len() / PAGE;
        main.extend(page(&joined(|r| &r.3), new, false));
        main.extend(page(&joined(|r| &r.2), new, true));
        let mut tables = Vec::new();
        let base = if new { 0 } else { main.len() };
        let mut add = |at: usize, bytes: Vec<u8>, main: &mut Vec<u8>| {
            put(main, at, base + tables.len(), 4);
            put(main, at + 4, bytes.len(), 4);
            tables.extend(bytes);
        };
        let list = |number: usize| {
            let mut out = [0x400u32.to_le_bytes(), (text_end as u32).to_le_bytes()].concat();
            out.extend(&number.to_le_bytes()[..if new { 4 } else { 2 }]);
            out
        };
        add(if new { 0xFA } else { 0xB8 }, list(first_page), &mut main);
        add(if new { 0x102 } else { 0xC0 }, list(first_page + 1), &mut main);
        if fast || new {
            // In the order they're read, the first having been put last. A change to a format comes before them.
            let mut plc: Vec<u8> = [0, split, text.len()].iter().flat_map(|n| (*n as u32).to_le_bytes()).collect();
            for (at, wide) in [(places[1], new), (places[0], false)] {
                plc.extend([0, 0]);
                plc.extend((if new && !wide { (at * 2) | 0x4000_0000 } else { at } as u32).to_le_bytes());
                plc.extend([0, 0]);
            }
            add(if new { 0x1A2 } else { 0x160 }, [&[1, 3, 0, 9, 9, 9, 2][..], &(plc.len() as u32).to_le_bytes(), &plc].concat(), &mut main);
        }
        put(&mut main, 0, if new { 0xA5EC } else { 0xA5DC }, 2);
        put(&mut main, 2, if new { 193 } else { 104 }, 2);
        put(&mut main, 0x0A, if fast { 4 } else { 0 } | if new { 0x200 } else { 0 }, 2);
        put(&mut main, 0x18, 0x400, 4);
        put(&mut main, 0x1C, text_end, 4);
        let len = |i: usize| paragraphs[i].0.chars().count();
        for (i, n) in [(0..10).map(len).sum::<usize>(), len(10), len(11) + len(12)].into_iter().enumerate() {
            put(&mut main, if new { 0x4C } else { 0x34 } + 4 * i, n, 4);
        }
        if new {
            return compound::build(&[("1Table", tables), ("WordDocument", main)]);
        }
        main.extend(tables);
        compound::build(&[("WordDocument", main)])
    }

    #[test]
    fn both_formats_read_with_their_looks_fields_table_and_notes() {
        for (new, fast) in [(false, false), (false, true), (true, false), (true, true)] {
            let bytes = sample(new, fast);
            let (confidence, why) = probe(&bytes).unwrap();
            assert!(confidence == Confidence::High && why.contains(if new { "Word 97" } else { "Word 95" }) && why.contains("fast-saved") == fast, "{why}");
            let doc = read(&bytes).unwrap();
            let kinds: Vec<&Block> = doc.blocks.iter().collect();
            assert_eq!(kinds[0], &Block::Header("Page 7".into()), "new {new} fast {fast}: {:#?}", doc.blocks);
            assert_eq!(kinds[1], &Block::Heading { level: 1, text: "Title".into() });
            let Block::Paragraph { runs, .. } = kinds[2] else { panic!("{:?}", kinds[2]) };
            assert!(runs[0].text == "Hello" && runs[0].style.bold && !runs[0].style.strike);
            assert!(runs[2].text == "world" && runs[2].style.strike && !runs[2].style.bold);
            assert!(runs.iter().any(|r| r.style.note && r.text == "1"));
            assert_eq!(runs.iter().map(|r| r.text.as_str()).collect::<String>(), "Hello world caf\u{E9}1 1999");
            assert!(matches!(kinds[3], Block::Paragraph { align: Align::Centre, .. }));
            let rows = |r: &[&str]| r.iter().map(|c| c.to_string()).collect::<Vec<_>>();
            assert_eq!(kinds[4], &Block::Table(vec![rows(&["", ""]), rows(&["a", "bee"]), rows(&["c", "d"])]));
            assert!(to_text(&doc).contains("Last"));
            assert_eq!(kinds.last().unwrap(), &&Block::Footnote { label: "1".into(), text: "The note.".into() });
        }
    }

    #[test]
    fn a_password_is_said_and_other_compound_files_are_left() {
        let mut main = vec![0u8; 5000];
        put(&mut main, 0, 0xA5EC, 2);
        put(&mut main, 2, 193, 2);
        put(&mut main, 0x0A, 0x100, 2);
        assert!(read(&compound::build(&[("WordDocument", main)])).unwrap_err().contains("password"));
        assert!(probe(&crate::xls::tests::sample(true)).is_none());
        assert!(probe(b"DOC").is_none());
    }

    #[test]
    fn damage_never_panics() {
        for (new, fast) in [(false, true), (true, true)] {
            let bytes = sample(new, fast);
            for len in (0..bytes.len()).step_by(13) {
                let _ = read(&bytes[..len]);
            }
            let mut seed = 7u32;
            let mut next = || {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (seed >> 8) as usize
            };
            for _ in 0..3000 {
                let mut bad = bytes.clone();
                for _ in 0..4 {
                    let at = 512 + next() % (bad.len() - 512);
                    bad[at] = next() as u8;
                }
                let _ = read(&bad);
            }
        }
    }

    /// The person's own documents, in the folder named by LIMONITER_DOC_FOLDER, printed as text.
    #[test]
    #[ignore = "needs the person's own Word documents"]
    fn real_documents_read() {
        let Some(folder) = std::env::var_os("LIMONITER_DOC_FOLDER") else { return };
        for path in std::fs::read_dir(folder).unwrap().flatten().map(|e| e.path()) {
            let bytes = std::fs::read(&path).unwrap();
            if let Some((_, why)) = probe(&bytes) {
                println!("#### {}: {why}\n{}", path.display(), read(&bytes).map_or_else(|e| e, |d| to_text(&d)));
            }
        }
    }
}
