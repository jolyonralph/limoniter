//! Psion Word documents of the EPOC32 machines: the Series 5, 5mx, Revo, netBook and Series 7, and the machines of
//! the same family that run the same Word.
//!
//! The format is described by the notes of the PsiConv project (Frodo Looijaard and others, GPL; the notes are the
//! "formats" folder, themselves Psion Word files, at github.com/kianryan/psiconv), read as a description of the bytes
//! and nothing taken from its code:
//! - A file starts with four longs: UID1 `0x10000037` (a direct file store), UID2 `0x1000006D` (a data file), UID3
//!   `0x1000007F` (Word) and a checksum of the three, made by xoring one constant for every bit that is set (the
//!   tables are in the notes; they are used here). At 0x10 is the offset of the section table: a byte that counts longs
//!   and then pairs of an identifier and an offset. The sections used here: `0x10000106` the text, `0x10000143` its
//!   layout, `0x100000CD` a password (the text is then encrypted), `0x10000104` the styles, `0x10000105` the page
//!   layout, `0x10000243` the editor's settings and `0x10000089` the application's identifier.
//! - The text section is a length (one byte holding twice the length, or a word holding four times it and 1, or a
//!   long holding eight times it and 3) and then the characters in Windows code page 1252 (other code pages exist on
//!   Psions sold elsewhere, which this doesn't know). Codes below 32: 6 ends a paragraph, 7 is a line break, 8 a hard
//!   page break, 9 a tab, 10 a tab that doesn't break, 11 a hard hyphen, 12 a possible hyphen, 14 where an object
//!   sits, 15 a visible space, 16 a hard space.
//! - The layout section: a word saying whether styles are used, a list of paragraph types (a byte counting them; each
//!   a long number, a paragraph layout list, a style byte when styles are used, a character layout list), a list of
//!   paragraphs (a long counting them; each the number of characters including its end mark, a type byte, and for type
//!   0 its own layout list, its style byte and the long count of its inline elements) and the list of inline elements
//!   (a long; each a type byte, a long count of characters and a character layout list, or for an object the identifier
//!   `0x10000051`, an offset and two sizes). A layout list is a long counting bytes and then codes: for characters
//!   `0x1D` italic, `0x1E` bold, `0x1F` superscript (1) or subscript (2), `0x20` underline, `0x21` strike-through (a
//!   byte each), `0x1C` size (a long), `0x19`/`0x1A` colours (3 bytes), `0x22` the font (a byte, then that many bytes,
//!   the last the family), `0x18`/`0x1B`/`0x23`/`0x24` a byte; for paragraphs `0x05` the alignment (0 left, 1 centre,
//!   2 right, 3 full) and the margins, spacing, borders, bullets and tabs.
//!
//! Checked against the seventeen Series 5 Word files that PsiConv's notes themselves are (the checksum, the section
//! table, the text and its paragraph counts, and the layout lists with bold and italic runs: all seventeen read with a
//! correct checksum; sixteen with their layout, one whose embedded-object entries don't fit what is described here
//! fell back to its plain text with a note), which were not kept. Named styles (Heading 1 and the like) are in the styles section and aren't followed, so a paragraph that is
//! bold or large only through its style shows plain; direct formatting is shown. Headers and footers, which sit in the
//! page layout section, are not read. Series 3, 3a and 3c Word files (SIBO machines) are a different format and aren't
//! read.

use super::{Align, Block, Builder, Confidence, Doc, Style};
use crate::i18n::{tf, tr};

const UID1: u32 = 0x1000_0037;
const UID2: u32 = 0x1000_006D;
const UID3: u32 = 0x1000_007F;
const SEC_TEXT: u32 = 0x1000_0106;
const SEC_LAYOUT: u32 = 0x1000_0143;
const SEC_PASSWORD: u32 = 0x1000_00CD;
const MAX_PARAGRAPHS: usize = 1_000_000;

/// The low half-words of the checksum's constants, for UID1, UID2 and UID3: bits 0 to 7 and then bits 16 to 23; bits 8
/// to 15 and 24 to 31 are the same shifted up by 16.
const SUM: [([u16; 8], [u16; 8]); 3] = [
    ([0x45A0, 0x8B40, 0x06A1, 0x0D42, 0x1A84, 0x3508, 0x6A10, 0xD420], [0xAA51, 0x4483, 0x8906, 0x022D, 0x045A, 0x08B4, 0x1168, 0x22D0]),
    ([0x76B4, 0xED68, 0xCAF1, 0x85C3, 0x1BA7, 0x374E, 0x6E9C, 0xDD38], [0x3730, 0x6E60, 0xDCC0, 0xA9A1, 0x4363, 0x86C6, 0x1DAD, 0x3B5A]),
    ([0x3331, 0x6662, 0xCCC4, 0x89A9, 0x0373, 0x06E6, 0x0DCC, 0x1B98], [0x1021, 0x2042, 0x4084, 0x8108, 0x1231, 0x2462, 0x48C4, 0x9188]),
];

fn checksum(uids: [u32; 3]) -> u32 {
    let mut sum = 0u32;
    for (uid, (low, high)) in uids.iter().zip(SUM.iter()) {
        for bit in 0..32 {
            if uid >> bit & 1 == 1 {
                let table = if bit < 16 { low } else { high };
                let v = u32::from(table[bit % 8]);
                sum ^= if bit % 16 < 8 { v } else { v << 16 };
            }
        }
    }
    sum
}

/// Reads little-endian numbers, giving `None` instead of going past the end.
struct Cur<'a> {
    b: &'a [u8],
    at: usize,
}

impl Cur<'_> {
    fn u8(&mut self) -> Option<u8> {
        let v = *self.b.get(self.at)?;
        self.at += 1;
        Some(v)
    }
    fn u16(&mut self) -> Option<u16> {
        let v = self.b.get(self.at..self.at + 2)?;
        self.at += 2;
        Some(u16::from_le_bytes([v[0], v[1]]))
    }
    fn u32(&mut self) -> Option<u32> {
        let v = self.b.get(self.at..self.at + 4)?;
        self.at += 4;
        Some(u32::from_le_bytes([v[0], v[1], v[2], v[3]]))
    }
    fn skip(&mut self, n: usize) -> Option<()> {
        let end = self.at.checked_add(n)?;
        (end <= self.b.len()).then(|| self.at = end)
    }
}

fn long(bytes: &[u8], at: usize) -> Option<u32> {
    Cur { b: bytes, at }.u32()
}

/// The section table: identifier and offset pairs.
fn sections(bytes: &[u8]) -> Option<Vec<(u32, usize)>> {
    let mut c = Cur { b: bytes, at: long(bytes, 0x10)? as usize };
    let longs = usize::from(c.u8()?);
    if longs % 2 != 0 {
        return None;
    }
    let mut out = Vec::new();
    for _ in 0..longs / 2 {
        let id = c.u32()?;
        let offset = c.u32()? as usize;
        if offset >= bytes.len() {
            return None;
        }
        out.push((id, offset));
    }
    Some(out)
}

pub fn probe(bytes: &[u8]) -> Option<(Confidence, String)> {
    let uid = |n: usize| long(bytes, 4 * n);
    if uid(0)? != UID1 || uid(1)? != UID2 || uid(2)? != UID3 {
        return None;
    }
    let sum_ok = uid(3)? == checksum([UID1, UID2, UID3]);
    let table = sections(bytes);
    let has_text = table.as_ref().is_some_and(|t| t.iter().any(|(id, _)| *id == SEC_TEXT));
    Some(match (sum_ok, has_text) {
        (true, true) => (Confidence::High, tr("a Psion file store with Word's identifier 0x1000007F, a correct checksum and a text section").into()),
        (_, true) => (Confidence::Medium, tr("Psion Word's identifiers and a text section, but the checksum is wrong").into()),
        _ => (Confidence::Low, tr("Psion Word's identifiers, but no readable section table with a text section").into()),
    })
}

/// A layout list: the long count of bytes, then the codes.
fn layout_list<'a>(c: &mut Cur<'a>) -> Option<&'a [u8]> {
    let n = c.u32()? as usize;
    let start = c.at;
    c.skip(n)?;
    c.b.get(start..start + n)
}

#[derive(Clone, Copy, Default)]
struct Look {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    script: u8,
    align: u8,
}

impl Look {
    fn style(self) -> Style {
        Style { bold: self.bold, italic: self.italic, underline: self.underline, strike: self.strike, superscript: self.script == 1, subscript: self.script == 2, ..Style::default() }
    }
}

/// What a list of codes does to a look, and what it asks for that isn't carried over.
fn apply_codes(codes: &[u8], look: &mut Look, skipped: &mut Vec<String>) -> Option<()> {
    let mut c = Cur { b: codes, at: 0 };
    let mut note = |what: &str| {
        if !skipped.iter().any(|s| s == what) {
            skipped.push(what.to_string());
        }
    };
    while c.at < codes.len() {
        match c.u8()? {
            0x01 | 0x19 | 0x1A => {
                c.skip(3)?;
                note(tr("colours"));
            }
            0x02..=0x04 | 0x07 | 0x09 | 0x0A | 0x10 | 0x16 => {
                c.skip(4)?;
                note(tr("indents, spacing and tab intervals"));
            }
            0x05 => look.align = c.u8()?,
            0x06 | 0x08 | 0x0B..=0x0F | 0x18 | 0x1B | 0x23 | 0x24 => {
                c.skip(1)?;
            }
            0x11..=0x14 => {
                c.skip(9)?;
                note(tr("borders"));
            }
            0x15 => {
                let n = usize::from(c.u8()?);
                c.skip(n)?;
                note(tr("bullets"));
            }
            0x17 => {
                c.skip(5)?;
                note(tr("tab stops"));
            }
            0x1C => {
                c.skip(4)?;
                note(tr("font sizes"));
            }
            0x1D => look.italic = c.u8()? != 0,
            0x1E => look.bold = c.u8()? != 0,
            0x1F => look.script = c.u8()?,
            0x20 => look.underline = c.u8()? != 0,
            0x21 => look.strike = c.u8()? != 0,
            0x22 => {
                let n = usize::from(c.u8()?);
                c.skip(n)?;
                note(tr("fonts"));
            }
            _ => return None,
        }
    }
    Some(())
}

/// One paragraph's spans, as (characters, look).
struct Para {
    chars: usize,
    spans: Vec<(usize, Look)>,
    align: u8,
}

/// The paragraphs of the layout section, with what each looks like, or `None` if the lists don't hold together.
fn read_layout(bytes: &[u8], at: usize, skipped: &mut Vec<String>) -> Option<(Vec<Para>, usize)> {
    let mut c = Cur { b: bytes, at };
    let styles = c.u16()? == 1;
    let types = usize::from(c.u8()?);
    let mut type_looks: Vec<(u32, Look)> = Vec::new();
    for _ in 0..types {
        let number = c.u32()?;
        let para = layout_list(&mut c)?;
        if styles {
            c.u8()?;
        }
        let chars = layout_list(&mut c)?;
        let mut look = Look::default();
        apply_codes(para, &mut look, skipped)?;
        apply_codes(chars, &mut look, skipped)?;
        type_looks.push((number, look));
    }
    let count = c.u32()? as usize;
    if count > MAX_PARAGRAPHS || count > bytes.len() {
        return None;
    }
    // Each paragraph: its characters, its own look (for type 0) and how many inline elements it has.
    let mut paras: Vec<(usize, Look, usize, bool)> = Vec::new();
    for _ in 0..count {
        let chars = c.u32()? as usize;
        let kind = c.u8()?;
        if kind == 0 {
            let list = layout_list(&mut c)?;
            if styles {
                c.u8()?;
            }
            let inline = c.u32()? as usize;
            let mut look = Look::default();
            apply_codes(list, &mut look, skipped)?;
            paras.push((chars, look, inline, true));
        } else {
            let look = type_looks.iter().find(|(n, _)| *n == u32::from(kind)).map(|(_, l)| *l)?;
            paras.push((chars, look, 0, false));
        }
    }
    let inline_total = c.u32()? as usize;
    if inline_total > bytes.len() {
        return None;
    }
    let mut out = Vec::new();
    for (chars, base, inline, own) in paras {
        let mut spans = Vec::new();
        let mut covered = 0usize;
        for _ in 0..inline {
            let kind = c.u8()?;
            let n = c.u32()? as usize;
            if kind == 0 {
                let list = layout_list(&mut c)?;
                let mut look = base;
                apply_codes(list, &mut look, skipped)?;
                spans.push((n, look));
            } else {
                c.skip(16)?;
                spans.push((n, base));
                skipped.push(tr("embedded objects").into());
            }
            covered = covered.checked_add(n)?;
        }
        if own && inline > 0 && covered != chars {
            return None;
        }
        if spans.is_empty() {
            spans.push((chars, base));
        }
        out.push(Para { chars, spans, align: base.align });
    }
    Some((out, c.at))
}

/// The text section's characters and where they start.
fn text_section(bytes: &[u8], at: usize) -> Option<(&[u8], usize)> {
    let mut c = Cur { b: bytes, at };
    let first = c.u8()?;
    let n = if first & 1 == 0 {
        usize::from(first >> 1)
    } else if first & 3 == 1 {
        c.at -= 1;
        (c.u16()? >> 2) as usize
    } else if first & 7 == 3 {
        c.at -= 1;
        (c.u32()? >> 3) as usize
    } else {
        return None;
    };
    let start = c.at;
    bytes.get(start..start.checked_add(n)?).map(|t| (t, start))
}

pub fn read(bytes: &[u8]) -> Result<Doc, String> {
    probe(bytes).ok_or_else(|| tr("This isn't a Psion Word file.").to_string())?;
    let table = sections(bytes).ok_or_else(|| tr("The file's section table can't be read.").to_string())?;
    let find = |id: u32| table.iter().find(|(i, _)| *i == id).map(|(_, o)| *o);
    if find(SEC_PASSWORD).is_some() {
        return Err(tr("This Psion Word file has a password, so its text is encrypted and can't be read.").into());
    }
    let text_at = find(SEC_TEXT).ok_or_else(|| tr("This Psion file has no text section.").to_string())?;
    let (text, start) = text_section(bytes, text_at).ok_or_else(|| tr("The text section is cut short.").to_string())?;
    let mut doc = Doc { format: "Psion Word (EPOC)".into(), ..Doc::default() };
    let mut skipped: Vec<String> = Vec::new();
    let layout = find(SEC_LAYOUT).and_then(|at| read_layout(bytes, at, &mut skipped)).map(|(p, _)| p).filter(|p| p.iter().map(|x| x.chars).sum::<usize>() == text.len());
    if layout.is_none() {
        let why = if find(SEC_LAYOUT).is_some() { tr("The layout lists don't fit the text, so it is shown without styles.") } else { tr("This document has no layout section, so its text is shown without styles.") };
        doc.problem(find(SEC_LAYOUT).unwrap_or(text_at), 0, why.into(), false);
    }
    let paras = layout.unwrap_or_else(|| {
        // Without a layout, every paragraph is plain: cut where the end marks are.
        let mut v = Vec::new();
        let mut last = 0;
        for (i, ch) in text.iter().enumerate() {
            if *ch == 6 {
                v.push(Para { chars: i + 1 - last, spans: vec![(i + 1 - last, Look::default())], align: 0 });
                last = i + 1;
            }
        }
        if last < text.len() {
            v.push(Para { chars: text.len() - last, spans: vec![(text.len() - last, Look::default())], align: 0 });
        }
        v
    });
    let mut b = Builder { width: 1, ..Builder::default() };
    let mut pos = 0usize;
    let mut aligned = false;
    let mut objects: Vec<usize> = Vec::new();
    for para in &paras {
        let mut spans = para.spans.iter();
        let mut left = 0usize;
        let mut look = Look::default();
        let mut ended = false;
        for _ in 0..para.chars {
            while left == 0 {
                match spans.next() {
                    Some((n, l)) => {
                        left = *n;
                        look = *l;
                    }
                    None => break,
                }
            }
            left = left.saturating_sub(1);
            let Some(&c) = text.get(pos) else { break };
            b.at = Some(start + pos);
            pos += 1;
            b.style = look.style();
            match c {
                6 => {
                    b.align = if para.align == 1 { Align::Centre } else { Align::Left };
                    aligned |= para.align >= 2;
                    b.end_paragraph();
                    ended = true;
                }
                7 => b.end_paragraph(),
                8 => b.block(Block::PageBreak),
                9 | 10 => b.push('\t'),
                11 => b.push('-'),
                12 => {}
                14 => objects.push(start + pos - 1),
                15 => b.push(' '),
                16 => b.push('\u{A0}'),
                0x20.. => b.push(crate::ansi_art::glyph(crate::charset::known("windows-1252"), c)),
                _ => {}
            }
        }
        if !ended && para.chars > 0 {
            b.end_paragraph();
        }
    }
    doc.blocks = b.finish();
    for at in objects.iter().take(8) {
        doc.problem(*at, 0, tr("An object (a picture, sheet or the like) sits here; objects aren't shown.").into(), false);
    }
    if aligned {
        doc.problem(text_at, 0, tr("Right-aligned and justified paragraphs are shown left-aligned.").into(), false);
    }
    skipped.sort();
    skipped.dedup();
    if !skipped.is_empty() {
        doc.problem(text_at, 0, tf!("Psion Word's {} aren't carried over.", skipped.join(", ")), false);
    }
    doc.notes.push(tr("Named styles (such as headings) aren't followed, and headers and footers aren't read.").into());
    doc.problems.sort_by_key(|p| p.at);
    Ok(doc)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::legacy_docs::to_text;

    fn long_le(v: u32) -> [u8; 4] {
        v.to_le_bytes()
    }

    fn list(codes: &[u8]) -> Vec<u8> {
        let mut v = long_le(codes.len() as u32).to_vec();
        v.extend_from_slice(codes);
        v
    }

    /// A document: the text (with end marks) and, for each paragraph, its characters and spans with their codes.
    pub fn make(text: &[u8], paragraphs: &[(usize, Vec<(usize, Vec<u8>)>, Vec<u8>)], password: bool) -> Vec<u8> {
        let mut f = Vec::new();
        for v in [UID1, UID2, UID3, checksum([UID1, UID2, UID3])] {
            f.extend(long_le(v));
        }
        f.extend(long_le(0)); // the table's offset, filled in below
        let text_at = f.len();
        assert!(text.len() < 64);
        f.push((text.len() * 2) as u8);
        f.extend_from_slice(text);
        let layout_at = f.len();
        f.extend([1, 0]); // styles used
        f.push(0); // no paragraph types
        f.extend(long_le(paragraphs.len() as u32));
        for (chars, spans, para_codes) in paragraphs {
            f.extend(long_le(*chars as u32));
            f.push(0);
            f.extend(list(para_codes));
            f.push(0x31); // style
            f.extend(long_le(spans.len() as u32));
        }
        let total: usize = paragraphs.iter().map(|p| p.1.len()).sum();
        f.extend(long_le(total as u32));
        for (_, spans, _) in paragraphs {
            for (n, codes) in spans {
                f.push(0);
                f.extend(long_le(*n as u32));
                f.extend(list(codes));
            }
        }
        let table_at = f.len();
        let mut entries = vec![(SEC_TEXT, text_at), (SEC_LAYOUT, layout_at)];
        if password {
            entries.push((SEC_PASSWORD, layout_at));
        }
        f.push((entries.len() * 2) as u8);
        for (id, at) in entries {
            f.extend(long_le(id));
            f.extend(long_le(at as u32));
        }
        f[0x10..0x14].copy_from_slice(&long_le(table_at as u32));
        f
    }

    pub fn sample() -> Vec<u8> {
        // "Letter\x06" centred, then "Plain bold italic\x06" with a bold and an italic span, then a tab line.
        let text = b"Letter\x06Plain bold italic\x06A\tB\x07C\x06";
        make(
            text,
            &[
                (7, vec![(7, vec![])], vec![0x05, 1]),
                (18, vec![(6, vec![]), (4, vec![0x1E, 1]), (1, vec![]), (7, vec![0x1D, 1, 0x20, 1])], vec![]),
                (6, vec![(6, vec![0x1C, 0xF0, 0, 0, 0])], vec![]),
            ],
            false,
        )
    }

    #[test]
    fn the_checksum_matches_the_one_in_real_files() {
        // The bytes `FE 9F 08 55` that every Series 5 Word file starts its fourth long with.
        assert_eq!(checksum([UID1, UID2, UID3]), 0x5508_9FFE);
    }

    #[test]
    fn a_word_file_reads_with_styles_and_alignment() {
        let bytes = sample();
        let (confidence, why) = probe(&bytes).unwrap();
        assert_eq!(confidence, Confidence::High, "{why}");
        let doc = read(&bytes).unwrap();
        assert_eq!(to_text(&doc), "Letter\nPlain bold italic\nA\tB\nC\n");
        let Block::Paragraph { runs, align } = &doc.blocks[0] else { panic!() };
        assert_eq!((runs[0].text.as_str(), *align), ("Letter", Align::Centre));
        let Block::Paragraph { runs, .. } = &doc.blocks[1] else { panic!() };
        assert!(runs.iter().any(|r| r.text == "bold" && r.style.bold));
        assert!(runs.iter().any(|r| r.text == "italic" && r.style.italic && r.style.underline && !r.style.bold));
        let (a, z) = runs[0].src.unwrap();
        assert_eq!(&bytes[a..z], b"Plain ");
        assert!(doc.notes.iter().any(|n| n.contains("font sizes")), "{:?}", doc.notes);
    }

    #[test]
    fn a_wrong_checksum_is_medium_and_a_password_stops_the_reader() {
        let mut bytes = sample();
        bytes[12] ^= 1;
        assert_eq!(probe(&bytes).unwrap().0, Confidence::Medium);
        let locked = make(b"x\x06", &[(2, vec![(2, vec![])], vec![])], true);
        assert!(read(&locked).unwrap_err().contains("password"));
    }

    #[test]
    fn a_layout_that_doesnt_fit_the_text_leaves_plain_text_and_a_note() {
        let bytes = make(b"One\x06Two\x06", &[(9, vec![(9, vec![])], vec![])], false);
        let doc = read(&bytes).unwrap();
        assert_eq!(to_text(&doc), "One\nTwo\n");
        assert!(doc.notes.iter().any(|n| n.contains("don't fit")), "{:?}", doc.notes);
    }

    #[test]
    fn other_files_are_not_psion_word() {
        assert!(probe(b"plain text").is_none());
        assert!(probe(&[0u8; 100]).is_none());
        let mut other = sample();
        other[8] = 0x88; // another application's identifier
        assert!(probe(&other).is_none());
    }

    #[test]
    fn truncations_and_random_bytes_never_panic() {
        let bytes = sample();
        for n in 0..bytes.len() {
            let _ = probe(&bytes[..n]);
            let _ = read(&bytes[..n]);
        }
        let mut x: u32 = 99;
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
