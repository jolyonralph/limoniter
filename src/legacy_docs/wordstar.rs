//! WordStar documents (3.x to 7), and HP's MemoMaker, which saves in the same form. As MicroPro's file format notes
//! and the many descriptions since give it: text with the last letter of each word's top bit set (for justifying),
//! &8D &0A for a line WordStar wrapped and &0D &0A for one the writer ended, &A0 for spaces it put in to justify, &1E
//! and &1F for soft hyphens, control characters that toggle print effects (^B bold, ^S underline, ^Y italic, and
//! more), dot commands at the start of a line (.pa for a new page, .he and .fo for the header and footer), and &1A
//! after the end. WordStar 5 and later add a 128-byte header (starting &1D &7D), extended characters as &1B c &1C,
//! and other embedded data between &1D and &1D.
//!
//! WordStar 5, 6 and 7 rest on MicroPro's "WordStar Release 7.0" file format document (17 March 1992, as kept at
//! sfwriter.com/wsformat.txt) and on nine real files of versions 5.0, 5.5, 6.0 and 7.0 looked at while writing this
//! (not kept): the 128-byte header is itself a "symmetrical sequence" of type 0 (&1D, a count of 125, type 0, the
//! version byte in BCD at offset 4, a driver name, &7D &00 &1D at the end). Every other sequence is &1D, a count
//! (the whole length less 3, two bytes, low first), a type byte, the data, the count again and &1D. Types read here:
//! 2 and &15 fonts (the typestyle word's bits 13-12 choose the set the extended characters are in: 0 code page 437,
//! 1 code page 850), 3 footnotes and 4 endnotes (the text between a line count and tag, and the trailing number),
//! 1 colour, 5 and 6 annotations and comments, 9 tabs, &B page ends (ignored), &D paragraph numbers, &E index items,
//! &F user print controls, &10 graphics inserts (a file name), &11 paragraph styles. A sequence whose two counts don't
//! agree is not trusted and is skipped as before, to the next &1D. WordStar 3 and 4 files have none of this, and are
//! read exactly as they were.

use super::{Align, Block, Builder, Confidence, Doc};
use crate::i18n::tf;

/// Whether bytes look like a WordStar document: text with no zero bytes, and either WordStar's soft line breaks or
/// its marked word ends throughout, which plain text never has, or WordStar 5's header.
pub fn looks_like(bytes: &[u8]) -> bool {
    let body = &bytes[..bytes.iter().position(|b| *b == 0x1A).unwrap_or(bytes.len())];
    if bytes.starts_with(&[0x1D, 0x7D]) && bytes.len() >= 128 {
        return true;
    }
    if body.len() < 16 || crate::basic_more::looks_like_bbc(bytes) {
        return false;
    }
    // Every byte has to mean something to WordStar: text (its top bit a word's mark, so with a printable character
    // under it), its soft returns and spaces, and a few print controls. Anything else is some other kind of file.
    let meaningless = body.iter().filter(|b| matches!(**b, 0x00 | 0x7F | 0xFF) || (**b >= 0x80 && **b < 0xA0 && !matches!(**b, 0x8D | 0x8A))).count();
    let controls = body.iter().filter(|b| **b < 0x20 && !matches!(**b, 0x0D | 0x0A | 0x09 | 0x0C)).count();
    if meaningless > 0 || controls * 20 > body.len() {
        return false;
    }
    let soft_breaks = body.windows(2).filter(|w| w == &[0x8D, 0x0A]).count();
    // A marked word end: a letter or punctuation with its top bit set, then a space or line end.
    let marked = body.windows(2).filter(|w| w[0] >= 0xA1 && w[0] <= 0xFE && matches!(w[1], b' ' | 0x0D | 0x8D | 0xA0)).count();
    let words = body.split(|b| matches!(b, b' ' | 0x0D | 0x0A | 0x8D | 0xA0)).filter(|w| !w.is_empty()).count().max(1);
    // Letters past ASCII in a code page are seldom followed by a space as often as one word in five.
    soft_breaks >= 2 || (marked >= 4 && marked * 5 >= words)
}

/// WordStar 5 and later's header, if the file starts with one.
struct Header {
    /// The version byte, in BCD: &50, &55, &60, &70, or nothing at all in some files.
    version: u8,
    /// Whether the end of the header is where the format says it is too.
    exact: bool,
}

fn header(bytes: &[u8]) -> Option<Header> {
    if bytes.len() < 128 || !bytes.starts_with(&[0x1D, 0x7D]) {
        return None;
    }
    let exact = bytes[2] == 0 && bytes[3] == 0 && bytes[125..128] == [0x7D, 0x00, 0x1D];
    Some(Header { version: bytes[4], exact })
}

fn version_name(version: u8) -> &'static str {
    match version {
        0x50 => "WordStar 5",
        0x55 => "WordStar 5.5",
        0x60 => "WordStar 6",
        0x70 => "WordStar 7",
        _ => "WordStar 5 or later",
    }
}

/// How sure the file is WordStar, and why: the exact header is High, a file that only starts like one Medium, soft line
/// ends Medium and marked word ends alone Low.
pub fn probe(bytes: &[u8]) -> Option<(Confidence, String)> {
    use crate::i18n::tr;
    if !looks_like(bytes) {
        return None;
    }
    if let Some(h) = header(bytes) {
        return Some(if h.exact {
            (Confidence::High, tf!("{}'s 128-byte header (version byte 0x{:02X})", version_name(h.version), h.version))
        } else {
            (Confidence::Medium, tr("starts like WordStar 5's header (&1D &7D), which doesn't end as it should").into())
        });
    }
    let soft_ends = bytes.windows(2).filter(|w| w == &[0x8D, 0x0A]).count();
    Some(if soft_ends >= 2 {
        (Confidence::Medium, tr("WordStar's soft line ends (&8D &0A)").into())
    } else {
        (Confidence::Low, tr("word ends marked by a top bit, as WordStar writes them").into())
    })
}

/// A symmetrical sequence at `at` (its &1D): its type, its data after the type, and where the next byte is. Both counts
/// have to agree and the closing &1D be there, or it isn't one.
fn sequence(body: &[u8], at: usize) -> Option<(u8, &[u8], usize)> {
    let count = usize::from(u16::from_le_bytes([*body.get(at + 1)?, *body.get(at + 2)?]));
    let end = at.checked_add(count)?;
    if count < 1 || body.get(end + 2) != Some(&0x1D) || body.get(end..end + 2)? != body.get(at + 1..at + 3)? {
        return None;
    }
    Some((*body.get(at + 3)?, body.get(at + 4..end)?, end + 3))
}

/// Where the text ends: at the first &1A that isn't inside a sequence, which may hold any byte.
fn text_end(bytes: &[u8], start: usize, sequences: bool) -> usize {
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            0x1A => return i,
            0x1D if sequences => i = sequence(bytes, i).map_or(i + 1, |s| s.2),
            _ => i += 1,
        }
    }
    bytes.len()
}

/// The words of a footnote or endnote: its text with the marks off, on one line.
fn note_text(data: &[u8]) -> String {
    // A line count and a tag word, then a conversion byte if the note has no internal tag; at the end an unused word,
    // the note's number and a conversion byte.
    let tagged = data.get(2..4).is_some_and(|t| t[1] & 0x80 != 0);
    let from = if tagged { 4 } else { 5 };
    let to = data.len().saturating_sub(5).max(from.min(data.len()));
    let text: String = data.get(from..to).unwrap_or(&[]).iter().filter(|c| **c >= 0x20 || matches!(**c, 0x0D)).map(|c| if *c == 0x0D { ' ' } else { char::from(c & 0x7F) }).collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What WordStar 5 and later hold between &1D and &1D that doesn't carry over, with where each first was.
#[derive(Default)]
struct Skipped(Vec<(&'static str, Vec<usize>, usize)>);

impl Skipped {
    fn add(&mut self, what: &'static str, at: usize, block: usize) {
        match self.0.iter_mut().find(|s| s.0 == what) {
            Some(s) => s.1.push(at),
            None => self.0.push((what, vec![at], block)),
        }
    }
}

fn skipped_name(what: &str) -> String {
    use crate::i18n::tr;
    match what {
        "font" => tr("font and size changes"),
        "colour" => tr("colour changes"),
        "tabs" => tr("tab settings and dot leaders"),
        "style" => tr("paragraph styles"),
        "comment" => tr("comments and annotations"),
        "graphic" => tr("graphics inserts"),
        "number" => tr("paragraph numbers"),
        "index" => tr("index items"),
        "print" => tr("user print controls"),
        "set" => tr("text in the math or symbol character sets"),
        _ => tr("other embedded data"),
    }
    .into()
}

/// What a dot command is, for the notes: the ones that don't carry over.
fn dot_name(command: &str) -> &'static str {
    match command {
        "mt" | "mb" | "pl" | "lm" | "rm" | "po" | "pm" => "margins and page length",
        "pn" | "op" | "pg" => "page numbering",
        "ls" | "lh" => "line spacing",
        "cw" | "ps" | "pf" | "ul" | "uj" | "oj" | "ig" => "print and justification settings",
        "cp" => "conditional page breaks",
        "df" | "rv" | "av" | "sv" | "fi" | "dm" | "ma" => "merge printing",
        "lq" | "bp" | "sr" | "xq" | "xr" | "xw" | "xx" => "printer settings",
        _ => "other commands",
    }
}

pub fn read(bytes: &[u8]) -> Doc {
    let mut notes: Vec<String> = Vec::new();
    let mut version = "WordStar";
    let mut start = 0;
    let head = header(bytes);
    if let Some(h) = &head {
        start = 128;
        version = version_name(h.version);
    }
    let ws5 = head.is_some();
    let body = &bytes[..text_end(bytes, start, ws5)];
    let body = &body[start..];
    // WordStar 5 and later: the set the extended characters are in, what couldn't be carried over, and the notes.
    let mut set = "cp437";
    let mut skipped = Skipped::default();
    let mut footnotes: Vec<Block> = Vec::new();
    let mut b = Builder::default();
    let mut dots: Vec<&'static str> = Vec::new();
    let mut printer_codes = 0;
    // Where the printer codes and other control codes WordStar's notes don't explain are, for the notes.
    let mut code_places: Vec<usize> = Vec::new();
    let mut first_block = 0;
    b.width = 1;
    let mut at_line_start = true;
    let mut i = 0;
    while i < body.len() {
        let byte = body[i];
        // A dot command fills its line, from a dot at its start to the hard return.
        if at_line_start && byte == b'.' {
            // In WordStar 5 and later a header or footer may hold sequences of its own (fonts, tab rulers), whose bytes
            // include line feeds; they're skipped whole.
            let mut end = i;
            let mut line = String::new();
            while end < body.len() && !matches!(body[end], 0x0D | 0x0A) {
                match ws5.then(|| sequence(body, end)).flatten() {
                    Some((.., next)) if body[end] == 0x1D => end = next,
                    _ => {
                        if end > i {
                            line.push(char::from(body[end] & 0x7F));
                        }
                        end += 1;
                    }
                }
            }
            let command: String = line.chars().take(2).collect::<String>().to_lowercase();
            let rest = line.get(2..).unwrap_or("").trim().to_string();
            match command.as_str() {
                "pa" => b.block(Block::PageBreak),
                "he" | "h1" => b.block(Block::Header(rest)),
                "fo" | "f1" => b.block(Block::Footer(rest)),
                c if c.starts_with('.') || c.starts_with(' ') || c.is_empty() => {}
                c => {
                    let name = dot_name(c);
                    if !dots.contains(&name) {
                        dots.push(name);
                    }
                }
            }
            i = end;
            while i < body.len() && matches!(body[i], 0x0D | 0x0A | 0x8D | 0x8A) {
                i += 1;
            }
            continue;
        }
        at_line_start = false;
        i += 1;
        b.at = Some(start + i - 1);
        match byte {
            // A line the writer ended: the end of a paragraph.
            0x0D => {
                if matches!(body.get(i), Some(0x0A | 0x8A)) {
                    i += 1;
                }
                b.end_paragraph();
                at_line_start = true;
            }
            // A line WordStar wrapped: the paragraph goes on. A soft hyphen at its end joins the word back up.
            0x8D => {
                if matches!(body.get(i), Some(0x0A | 0x8A)) {
                    i += 1;
                }
                at_line_start = true;
                // A dot at the start of a wrapped line is text, not a command.
                if body.get(i) == Some(&b'.') {
                    at_line_start = false;
                }
            }
            // Line feeds, plain or with WordStar's top bit (as it writes them in double-spaced text).
            0x0A | 0x8A => {}
            // Soft hyphens, shown only where WordStar broke a word at a line's end.
            0x1E | 0x1F => {}
            // Spaces WordStar put in to justify a line come before a word's real space, and go. Only where no real
            // space follows do they stand for one.
            0xA0 => {
                while body.get(i) == Some(&0xA0) {
                    i += 1;
                }
                if body.get(i) != Some(&b' ') && !b.current().ends_with(' ') && !b.current().is_empty() {
                    b.push(' ');
                }
            }
            0x02 | 0x04 => b.style.bold = !b.style.bold,
            0x13 => b.style.underline = !b.style.underline,
            0x19 => b.style.italic = !b.style.italic,
            0x18 => b.style.strike = !b.style.strike,
            0x14 => b.style.superscript = !b.style.superscript,
            0x16 => b.style.subscript = !b.style.subscript,
            0x09 => b.push('\t'),
            // A non-breaking space.
            0x0F => b.push('\u{A0}'),
            0x0C => b.block(Block::PageBreak),
            // Overprint: the character after it is struck over the one before, which is what's read.
            0x08 => i += 1,
            // WordStar 5's extended characters: &1B, the character, &1C. They're the PC's, code page 437 or, after a font
            // that says so, 850.
            0x1B => {
                if let (Some(&c), Some(&0x1C)) = (body.get(i), body.get(i + 1)) {
                    b.push(crate::ansi_art::glyph(crate::charset::known(set), c));
                    i += 2;
                }
            }
            // WordStar 5's embedded data, from &1D to &1D: fonts, notes and the like.
            0x1D => {
                let here = start + i - 1;
                let block = b.blocks_so_far();
                let Some((kind, data, next)) = ws5.then(|| sequence(body, i - 1)).flatten() else {
                    let end = body[i..].iter().position(|c| *c == 0x1D).map_or(body.len(), |n| i + n + 1);
                    printer_codes += 1;
                    if code_places.is_empty() { first_block = b.blocks_so_far(); }
                    code_places.push(here);
                    i = end;
                    continue;
                };
                i = next;
                match kind {
                    // Fonts: the typestyle word says which set the extended characters are in.
                    0x02 | 0x15 => {
                        skipped.add("font", here, block);
                        if kind == 0x02 && data.len() >= 6 {
                            match (data[5] >> 4) & 3 {
                                0 => set = "cp437",
                                1 => set = "cp850",
                                _ => skipped.add("set", here, block),
                            }
                        }
                    }
                    0x01 => skipped.add("colour", here, block),
                    0x03 | 0x04 => {
                        let text = note_text(data);
                        let number = u16::from_le_bytes([data.get(data.len().wrapping_sub(3)).copied().unwrap_or(0), data.get(data.len().wrapping_sub(2)).copied().unwrap_or(0)]);
                        let label = if number > 0 && number < 1000 { number.to_string() } else { (footnotes.len() + 1).to_string() };
                        let style = b.style;
                        b.style = super::Style { note: true, ..Default::default() };
                        for c in label.chars() {
                            b.push(c);
                        }
                        b.style = style;
                        footnotes.push(Block::Footnote { label, text });
                    }
                    0x05 | 0x06 => skipped.add("comment", here, block),
                    0x09 => skipped.add("tabs", here, block),
                    0x0D => skipped.add("number", here, block),
                    0x0E => skipped.add("index", here, block),
                    0x0F => skipped.add("print", here, block),
                    0x10 => skipped.add("graphic", here, block),
                    0x11 => skipped.add("style", here, block),
                    // Page ends are only what WordStar worked out while it printed; the truncation mark and the
                    // Japanese shift change nothing here.
                    0x0B | 0x16 | 0x17 => {}
                    _ => skipped.add("other", here, block),
                }
            }
            // The index marker's own place is of no use outside WordStar 5 and later's index.
            0x0B if ws5 => {}
            // Alternate pitch, user print codes, print pauses and phantom characters: printer matters.
            0x01 | 0x03 | 0x05 | 0x06 | 0x07 | 0x0E | 0x11 | 0x12 | 0x17 => {
                printer_codes += 1;
                if code_places.is_empty() { first_block = b.blocks_so_far(); }
                code_places.push(start + i - 1);
            }
            c if c < 0x20 => {
                printer_codes += 1;
                if code_places.is_empty() { first_block = b.blocks_so_far(); }
                code_places.push(start + i - 1);
            }
            // Everything else is text, its top bit only WordStar's mark.
            c => b.push(char::from(c & 0x7F)),
        }
    }
    let mut doc = Doc { format: version.into(), ..Doc::default() };
    let mut blocks = b.finish();
    // A centred line, in WordStar, is one indented by its own spaces; only a whole document of them would say so.
    for block in &mut blocks {
        if let Block::Paragraph { align, .. } = block {
            *align = Align::Left;
        }
    }
    if !dots.is_empty() {
        notes.push(crate::i18n::tf!("WordStar's dot commands for {} aren't carried over.", dots.join(", ")));
    }
    blocks.extend(footnotes);
    doc.blocks = blocks;
    doc.notes = notes;
    // Everything that wasn't carried over, in the order it comes in the file.
    let mut problems: Vec<(usize, usize, String)> = Vec::new();
    for (what, places, block) in skipped.0 {
        let list: Vec<String> = places.iter().take(8).map(|at| format!("0x{at:X}")).collect();
        let more = if places.len() > 8 { ", \u{2026}" } else { "" };
        problems.push((places[0], block, tf!("{} ({}) aren't carried over, at {}{}", skipped_name(what), places.len(), list.join(", "), more)));
    }
    if printer_codes > 0 {
        let places: Vec<String> = code_places.iter().take(8).map(|at| format!("0x{at:X}")).collect();
        let more = if code_places.len() > 8 { ", \u{2026}" } else { "" };
        problems.push((code_places[0], first_block, crate::i18n::tf!("{} printer code(s), such as pitch changes and pauses, aren't carried over, at {}{}", printer_codes, places.join(", "), more)));
    }
    problems.sort_by_key(|p| p.0);
    for (at, block, text) in problems {
        doc.problem(at, block, text, false);
    }
    doc
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::{Target, to_text};
    use super::*;

    /// A word with its last letter marked, as WordStar saves it.
    fn marked(word: &str) -> Vec<u8> {
        let mut bytes = word.as_bytes().to_vec();
        if let Some(last) = bytes.last_mut() {
            *last |= 0x80;
        }
        bytes
    }

    #[test]
    fn wordstar_paragraphs_join_wrapped_lines_and_drop_the_marks() {
        let mut doc = b"Dear Dad,\r\n\r\n".to_vec();
        for word in ["As", "I", "said", "on", "the"] {
            doc.extend(marked(word));
            doc.push(b' ');
        }
        doc.extend(b"\x8D\nphone, it was good.\r\n\x1A\x1A\x1A");
        assert!(looks_like(&doc));
        let converted = read(&doc);
        assert_eq!(to_text(&converted), "Dear Dad,\n\nAs I said on the phone, it was good.\n");
        assert!(converted.notes.is_empty());
    }

    #[test]
    fn wordstar_print_effects_dot_commands_and_soft_characters() {
        let doc = b".he Letter to Dad\r\n.mt 3\r\nThis is \x02bold\x02 and \x13under\x13 and \x19it\x19.\r\nA soft hy\x1Fphen and\xA0\xA0 justified\xA0text.\r\n.pa\r\nPage two \x01wide\x0E.\r\n";
        let converted = read(doc);
        assert_eq!(converted.blocks[0], Block::Header("Letter to Dad".into()));
        assert_eq!(Target::Markdown.write(&converted), "<!-- Header: Letter to Dad -->\n\nThis is **bold** and <u>under</u> and *it*.\\\nA soft hyphen and justified text.\n\n---\n\nPage two wide.\n");
        assert_eq!(converted.notes[0], "WordStar's dot commands for margins and page length aren't carried over.");
        assert!(converted.notes[1].starts_with("At byte 0x") && converted.notes[1].contains("2 printer code(s)"), "{:?}", converted.notes);
        assert_eq!(converted.problems.len(), 1);
        assert!(Target::Rtf.write(&converted).contains("{\\b bold}"));
    }

    #[test]
    fn plain_text_and_other_files_are_not_taken_for_wordstar() {
        assert!(!looks_like(b"Just a plain text file, nothing special in it at all.\r\n"));
        assert!(!looks_like(&[0u8; 200]));
        assert!(!looks_like("Caf\u{E9} na\u{EF}ve r\u{E9}sum\u{E9} in Latin-1 text with accents here and there".as_bytes()));
        // A tokenised BBC BASIC program has &8D and top-bit bytes too.
        assert!(!looks_like(&[0x0D, 0, 10, 20, 0xE5, 0x8D, 0x54, 0x4A, 0x40, b':', 0xF1, b'"', b'H', b'I', b' ', b'T', b'H', b'E', b'R', b'E', b'"', 0x0D, 0xFF]));
        // Bytes that are nothing to WordStar.
        let mut odd = b"Some words here and more words there, \x8D\n then \x8D\n more".to_vec();
        odd.push(0x80);
        assert!(!looks_like(&odd));
    }

    /// WordStar 5 and later's header: a symmetrical sequence of type 0, 128 bytes, the version in BCD, a driver name.
    pub fn header_for(version: u8, driver: &str) -> Vec<u8> {
        let mut h = vec![0x1D, 0x7D, 0x00, 0x00, version];
        h.extend(driver.bytes());
        h.resize(125, 0);
        h.extend([0x7D, 0x00, 0x1D]);
        h
    }

    /// A symmetrical sequence: &1D, the count (the length less 3), the type, the data, the count and &1D.
    fn seq(kind: u8, data: &[u8]) -> Vec<u8> {
        let count = (data.len() + 4) as u16;
        let mut v = vec![0x1D];
        v.extend(count.to_le_bytes());
        v.push(kind);
        v.extend(data);
        v.extend(count.to_le_bytes());
        v.push(0x1D);
        v
    }

    /// A WordStar 5.5 document with a font, tabs, a page end that holds a &1A, a footnote, a comment and a graphic.
    pub fn sample5() -> Vec<u8> {
        let mut d = header_for(0x55, "HPLJII");
        d.extend(seq(0x02, &[0xB4, 0, 0xF0, 0, 0x00, 0x10, 0xB4, 0, 0xF0, 0, 0x00, 0x00]));
        d.extend(seq(0x09, &[0x08, 0x07, 0x08, 0x07, 0xA0, 0x0A]));
        d.extend(b"The ");
        d.extend(marked("cost"));
        d.extend(b" was \x02high\x02 and \x13under\x13 at 5\x1B\x9B\x1C each");
        d.extend(seq(0x03, &[1, 0, 0, 0, 0, b'S', b'e', b'e', b' ', b'p', b'.', 0x0D, b'5', 0, 0, 1, 0, 0]));
        d.extend(b".\r\n");
        d.extend(seq(0x0B, &[0x1A, 0x00, 0x37, 0x1A, 0x1A]));
        d.extend(seq(0x05, &[1, 0, 0, 0, 0, b'n', b'o', b't', b'e', 0, 0, 0, 0, 0]));
        d.extend(b"Second paragraph, after a page end with a Z in it.\r\n");
        d.extend(seq(0x10, b"PICTURE.PCX"));
        d.extend(b"\r\n.pa\r\nLast page.\r\n\x1A");
        d
    }

    #[test]
    fn wordstar_5_to_7_headers_are_told_by_their_version_byte() {
        for (version, name) in [(0x50, "WordStar 5"), (0x55, "WordStar 5.5"), (0x60, "WordStar 6"), (0x70, "WordStar 7"), (0x00, "WordStar 5 or later")] {
            let mut d = header_for(version, "EPSON");
            d.extend(b"Some text here.\r\n");
            let (confidence, why) = probe(&d).unwrap();
            assert_eq!(confidence, Confidence::High);
            assert!(why.starts_with(name), "{why}");
            assert_eq!(read(&d).format, name);
        }
        // Starting like a header is only Medium when its end isn't where it should be.
        let mut loose = vec![0x1D, 0x7D];
        loose.resize(140, b' ');
        assert_eq!(probe(&loose).unwrap().0, Confidence::Medium);
        assert_eq!(read(&loose).format, "WordStar 5 or later");
    }

    #[test]
    fn wordstar_5_sequences_are_read_whole_and_the_text_around_them_comes_through() {
        let doc = read(&sample5());
        let md = Target::Markdown.write(&doc);
        assert!(md.contains("The cost was **high** and <u>under</u> at 5\u{F8} each[^1]."), "{md}");
        assert!(md.contains("[^1]: See p. 5"), "the footnote: {md}");
        assert!(md.contains("Second paragraph, after a page end with a Z in it."), "a &1A inside a sequence doesn't end the text: {md}");
        assert!(md.contains("Last page."), "{md}");
        assert!(md.contains("---"), "{md}");
        let notes = doc.notes.join("\n");
        assert!(notes.contains("font and size changes (1)") && notes.contains("tab settings") && notes.contains("comments and annotations (1)") && notes.contains("graphics inserts (1)"), "{notes}");
        assert!(!notes.contains("printer code"), "no sequence is counted as a printer code: {notes}");
        // Each note has the byte it is at, and they are in the order of the file.
        let places: Vec<usize> = doc.problems.iter().map(|p| p.at).collect();
        assert_eq!(places.len(), 4);
        assert_eq!(places[0], 128);
        assert!(places.windows(2).all(|w| w[0] < w[1]), "{places:?}");
    }

    #[test]
    fn a_font_that_says_850_changes_the_extended_characters() {
        let mut d = header_for(0x60, "HP");
        d.extend(b"a\x1B\x9B\x1Cb");
        d.extend(seq(0x02, &[0xB4, 0, 0xF0, 0, 0x00, 0x10, 0xB4, 0, 0xF0, 0, 0x00, 0x00]));
        d.extend(b"c\x1B\x9B\x1Cd\x1B\xEE\x1Ce\r\n");
        let text = to_text(&read(&d));
        assert_eq!(text, "a\u{A2}bc\u{F8}d\u{AF}e\n");
    }

    #[test]
    fn wordstar_5_bytes_are_linked_past_the_header() {
        let d = sample5();
        let doc = read(&d);
        let Block::Paragraph { runs, .. } = &doc.blocks[0] else { panic!("{:?}", doc.blocks) };
        let (from, to) = runs[0].src.unwrap();
        assert_eq!(&d[from..from + 3], b"The");
        assert!(to > from && from > 128);
    }

    #[test]
    fn a_sequence_whose_counts_disagree_is_not_trusted() {
        let mut d = header_for(0x50, "X");
        d.extend(b"before ");
        let mut bad = seq(0x09, &[1, 2, 3, 4, 5, 6]);
        let n = bad.len();
        bad[n - 3] ^= 0x04;
        d.extend(bad);
        d.extend(b" after\r\n");
        let doc = read(&d);
        assert_eq!(to_text(&doc), "before  after\n");
        assert!(doc.notes.iter().any(|n| n.contains("printer code")), "{:?}", doc.notes);
    }

    #[test]
    fn wordstar_3_and_4_read_as_they_did_before_5_to_7_were_added() {
        // The index marker and an &1D pair are printer matters without a header.
        let doc = read(b"One \x0Bmark\r\nTwo \x1D\x01\x02\x1D three\r\n");
        assert_eq!(to_text(&doc), "One mark\nTwo  three\n");
        assert_eq!(doc.format, "WordStar");
        assert!(doc.notes[0].contains("2 printer code(s)"), "{:?}", doc.notes);
        // A &1A ends the text even when something &1D-like is in front of it.
        assert_eq!(to_text(&read(b"Text\r\n\x1D\x1A")), "Text\n");
        assert!(!looks_like(b"\x1D\x7Dshort"));
    }

    #[test]
    fn wordstar_5_damage_never_panics() {
        let good = sample5();
        for n in 0..good.len() {
            let _ = read(&good[..n]);
            let _ = probe(&good[..n]);
        }
        let mut x: u32 = 7;
        for round in 0..300 {
            let mut bytes = good.clone();
            for _ in 0..(1 + round % 10) {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let at = (x >> 8) as usize % bytes.len();
                bytes[at] = (x >> 24) as u8;
            }
            let _ = read(&bytes);
        }
        // Counts that run off the end, or around it.
        let mut d = header_for(0x70, "X");
        d.extend([0x1D, 0xFF, 0xFF, 0x03, 1, 2, 3]);
        d.extend([0x1D, 0x00, 0x00, 0x03, 0x1D]);
        let _ = read(&d);
    }
}
