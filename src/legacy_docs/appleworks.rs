//! AppleWorks "classic" word processor documents (ProDOS file type $1A, "AWP"), from the Apple II.
//!
//! What this reads is described by two sources:
//! - Apple's *Apple II File Type Note $1A, AppleWorks Word Processor File* (for AppleWorks 3.0), which is the
//!   specification of the bytes; and
//! - Andy McFadden's CiderPress II, `FileConv/Doc/AppleWorks-notes.md` and `AppleWorksWP.cs` (Apache License 2.0,
//!   Copyright 2023 faddenSoft, github.com/fadden/CiderPress2), a working reader that was used as the reference for
//!   the details the note leaves open. The layout below follows it (a 300-byte header, line records of two bytes
//!   and a body, the command codes $D4 to $F7 and the character codes $01 to $18); the code is written afresh here
//!   for the model of this module, so no part of it is copied.
//!
//! Facts used:
//! - The file is a 300-byte header, then line records, then $FF $FF, then optional tags. Byte 4 of the header is
//!   always 79 and bytes 5 to 83 are the tab ruler (the 80th byte is zero in real files) (`=` and `|` in versions 1 and 2; `<` `^` `>` `.` in 3 and later).
//!   Byte 183 is the version of the "save format" that wrote it: 30 for AppleWorks 3.0 and later, which follow the
//!   header with two bytes to skip.
//! - A line record starts with two bytes, data and code. Code $00 is a text line (the data byte is the length of the
//!   rest: a byte for where the line ends on the screen, a byte for its length and its carriage return flag in the top
//!   bit, then the text); code $D0 is a carriage return (a blank line); codes $D1 to $FE are command lines (margins,
//!   justification, headers and footers and the rest) with their one value in the data byte.
//! - In a text line, $01 to $08 start and stop bold, superscript, subscript and underline; $09 is the page number,
//!   $0A keyboard entry, $0B a space that doesn't break a line, $0C a mail merge mark, $0E the date, $0F the time,
//!   $16 a tab and $17 a tab fill. $20 to $7F are ASCII. AppleWorks 5 added inverse text ($80 to $9F, $A0 to $BF and
//!   $E0 to $FF as the characters with the top bit cleared) and MouseText ($C0 to $DF).
//! - ProDOS keeps the file type ($1A) outside the file, and the auxiliary type holds lower case flags for the name;
//!   Limoniter's image browser shows both, and names the file with `.awp` so that it's known without its directory entry.
//!
//! Not verified against real files: no AppleWorks document was among the images Limoniter had to test with, so the
//! tests use documents built byte by byte from the descriptions above. AppleWorks 1 and 2 (whose tab rulers use `=`
//! and `|`) and 4 and 5 are read as 3.0 is described; only 3.0's note is a specification.

use super::{Align, Block, Builder, Confidence, Doc};
use crate::i18n::{tf, tr};

const HEADER: usize = 300;
const TAB_RULER: std::ops::Range<usize> = 5..84;
const SAVE_FORMAT: usize = 183;

const CR_LINE: u8 = 0xD0;
const CMD_HEADER_END: u8 = 0xD5;
const CMD_FOOTER_END: u8 = 0xD6;
const CMD_RIGHT: u8 = 0xD7;
const CMD_JUSTIFY: u8 = 0xDF;
const CMD_UNJUSTIFY: u8 = 0xE0;
const CMD_CENTRE: u8 = 0xE1;
const CMD_NEW_PAGE: u8 = 0xE9;
const CMD_HEADER: u8 = 0xEC;
const CMD_FOOTER: u8 = 0xED;
const CMD_PAGE_BREAK: std::ops::RangeInclusive<u8> = 0xF4..=0xF7;

/// Where the first line record is: AppleWorks 3.0 and later put two bytes before it.
fn first_record(bytes: &[u8]) -> usize {
    HEADER + if bytes[SAVE_FORMAT] >= 30 { 2 } else { 0 }
}

/// How many line records there are, and where the end marker's last byte is if they run cleanly up to one.
fn chain(bytes: &[u8]) -> (usize, Option<usize>) {
    let mut at = first_record(bytes);
    let mut records = 0;
    loop {
        if at + 2 > bytes.len() {
            return (records, None);
        }
        let (data, code) = (bytes[at], bytes[at + 1]);
        if data == 0xFF && code == 0xFF {
            return (records, Some(at + 2));
        }
        at += 2;
        match code {
            0 => {
                // The two bytes of where the line ends and how long it is come first.
                if data < 2 || at + usize::from(data) > bytes.len() || usize::from(bytes[at + 1] & 0x7F) != usize::from(data) - 2 {
                    return (records, None);
                }
                at += usize::from(data);
            }
            CR_LINE..=0xFE => {}
            _ => return (records, None),
        }
        records += 1;
    }
}

pub fn probe(name: &str, bytes: &[u8]) -> Option<(Confidence, String)> {
    if bytes.len() < HEADER + 2 || bytes.len() > super::MOST_OPENED_BYTES || bytes[4] != 79 {
        return None;
    }
    if !bytes[TAB_RULER].iter().all(|c| b"=<^>.|".contains(c)) {
        return None;
    }
    let named = name.to_lowercase().ends_with(".awp");
    let (records, end) = chain(bytes);
    let version = if bytes[SAVE_FORMAT] >= 30 { tr("AppleWorks 3.0 or later") } else { tr("AppleWorks 1 to 3") };
    let how = if named { tr(", named .awp (ProDOS type $1A)") } else { "" };
    Some(match end {
        Some(_) if records > 0 => (Confidence::High, tf!("a 300-byte header with 79 at byte 4 and a tab ruler, {} line record(s) ending in $FFFF; {}{}", records, version, how)),
        Some(_) => (Confidence::Medium, tf!("a 300-byte header with 79 at byte 4 and a tab ruler, then $FFFF and no lines; {}{}", version, how)),
        None => (Confidence::Medium, tf!("a 300-byte header with 79 at byte 4 and a tab ruler; the line records stop making sense after {} of them{}", records, how)),
    })
}

/// Why a command line isn't carried over, grouped as a person would name them.
fn command_group(code: u8) -> String {
    match code {
        0xD8..=0xDB | 0xE2..=0xE5 => tr("margin, paper size and character pitch settings"),
        0xDC | 0xDD => tr("proportional spacing settings"),
        0xDE => tr("indent settings"),
        0xE6..=0xE8 => tr("line spacing settings"),
        0xEF | 0xF3 => tr("page numbering commands"),
        0xEA | 0xEB | 0xEE | 0xF0..=0xF2 => tr("groups, pauses, markers and skipped lines"),
        CMD_RIGHT | CMD_JUSTIFY => tr("right and full justification settings"),
        _ => tr("other command lines"),
    }
    .into()
}

/// A character that isn't plain ASCII, as the text of a line: inverse and MouseText as AppleWorks 5 stores them.
fn high_char(c: u8) -> (char, bool, bool) {
    // (character, inverse, mouse text)
    match c {
        0x80..=0x9F => (char::from(c ^ 0xC0), true, false),
        0xA0..=0xBF | 0xE0..=0xFF => (char::from(c & 0x7F), true, false),
        _ => ('\u{25AF}', false, true),
    }
}

/// A header or footer being collected, line by line.
struct Capture {
    footer: bool,
    lines: Vec<String>,
    current: String,
}

pub fn read(bytes: &[u8]) -> Result<Doc, String> {
    if bytes.len() < HEADER + 2 || bytes[4] != 79 {
        return Err(tr("This isn't an AppleWorks word processor file: its header is missing.").into());
    }
    let mut doc = Doc { format: "AppleWorks".into(), ..Doc::default() };
    let mut b = Builder { width: 1, ..Builder::default() };
    let mut align = Align::Left;
    let mut capture: Option<Capture> = None;
    let mut skipped: Vec<(String, usize, usize)> = Vec::new();
    let mut odd: Vec<usize> = Vec::new();
    // Whether the last text line was cut by word wrap rather than a carriage return.
    let mut wrapped = false;
    let mut at = first_record(bytes);
    let mut finished = false;
    while at + 2 <= bytes.len() {
        let (data, code) = (bytes[at], bytes[at + 1]);
        let record = at;
        at += 2;
        if data == 0xFF && code == 0xFF {
            finished = true;
            break;
        }
        match code {
            0 => {
                let end = at + usize::from(data);
                if data < 2 || end > bytes.len() {
                    doc.problem(record, b.blocks_so_far(), tr("A text line at this byte is cut short, so reading stops here.").into(), true);
                    break;
                }
                let line = &bytes[at..end];
                let (tab_flag, count) = (line[0], line[1]);
                if usize::from(count & 0x7F) != usize::from(data) - 2 {
                    doc.problem(record, b.blocks_so_far(), tf!("A text line's length ({}) doesn't match its record ({}).", count & 0x7F, data - 2), false);
                }
                if tab_flag == 0xFF {
                    // A ruler kept in the text: tab stops, which the model hasn't a place for.
                    skipped.push((tr("rulers").into(), record, b.blocks_so_far()));
                } else {
                    if wrapped && capture.is_none() {
                        let next_is_space = line.get(2) == Some(&0x20);
                        if !b.current().ends_with(' ') && !next_is_space && line.len() > 2 {
                            b.at = Some(at + 2);
                            b.push(' ');
                        }
                    }
                    for (i, &c) in line.iter().enumerate().skip(2) {
                        let place = at + i;
                        b.at = Some(place);
                        let mut ch = None;
                        match c {
                            0x01 | 0x02 => b.style.bold = c == 1,
                            0x03 | 0x04 => b.style.superscript = c == 3,
                            0x05 | 0x06 => b.style.subscript = c == 5,
                            0x07 | 0x08 => b.style.underline = c == 7,
                            0x09 => ch = Some(if capture.is_some() { "#".to_string() } else { tr("[page number]").to_string() }),
                            0x0A => ch = Some(tr("[keyboard entry]").to_string()),
                            0x0B => ch = Some("\u{A0}".to_string()),
                            0x0C => ch = Some(tr("[mail merge]").to_string()),
                            0x0E => ch = Some(tr("[date]").to_string()),
                            0x0F => ch = Some(tr("[time]").to_string()),
                            0x16 => ch = Some("\t".to_string()),
                            0x17 => ch = Some(" ".to_string()),
                            0x20..=0x7E => ch = Some(char::from(c).to_string()),
                            0x7F => {}
                            0x80..=0xFF => {
                                let (shown, inverse, mouse) = high_char(c);
                                if inverse {
                                    skipped.push((tr("inverse text, shown as ordinary").into(), place, b.blocks_so_far()));
                                }
                                if mouse {
                                    skipped.push((tr("MouseText characters, shown as a box").into(), place, b.blocks_so_far()));
                                }
                                ch = Some(shown.to_string());
                            }
                            _ => odd.push(place),
                        }
                        if let Some(text) = ch {
                            match capture.as_mut() {
                                Some(held) => held.current.push_str(&text),
                                None => text.chars().for_each(|x| b.push(x)),
                            }
                        }
                    }
                    wrapped = count & 0x80 == 0;
                    if count & 0x80 != 0 {
                        end_line(&mut b, &mut capture, align);
                    }
                }
                at = end;
            }
            CR_LINE => {
                wrapped = false;
                end_line(&mut b, &mut capture, align);
            }
            CMD_HEADER | CMD_FOOTER => {
                if !b.current().is_empty() {
                    b.end_paragraph();
                }
                capture = Some(Capture { footer: code == CMD_FOOTER, lines: Vec::new(), current: String::new() });
            }
            CMD_HEADER_END | CMD_FOOTER_END => {
                if let Some(held) = capture.take() {
                    close(&mut b, held);
                }
            }
            CMD_CENTRE => align = Align::Centre,
            CMD_UNJUSTIFY => align = Align::Left,
            CMD_NEW_PAGE => b.block(Block::PageBreak),
            c if CMD_PAGE_BREAK.contains(&c) => skipped.push((tr("page breaks AppleWorks worked out itself").into(), record, b.blocks_so_far())),
            0x01..=0xCF => {
                doc.problem(record, b.blocks_so_far(), tf!("A line record with the unknown code ${:02X} is skipped.", code), false);
            }
            _ => skipped.push((command_group(code), record, b.blocks_so_far())),
        }
        if code == CMD_RIGHT {
            align = Align::Left;
        }
    }
    if let Some(held) = capture.take() {
        close(&mut b, held);
    }
    if !finished && doc.problems.iter().all(|p| !p.stopped) {
        doc.problem(at.min(bytes.len()), b.blocks_so_far(), tr("The file ends before the $FFFF that closes a document; it may be cut short.").into(), true);
    }
    if finished && at < bytes.len() && bytes.len() - at > 4 {
        doc.notes.push(tf!("{} byte(s) of tags follow the end of the document; they're not read.", bytes.len() - at));
    }
    if let Some(first) = odd.first() {
        let places: Vec<String> = odd.iter().take(8).map(|p| format!("0x{p:X}")).collect();
        doc.problem(*first, 0, tf!("{} control code(s) AppleWorks' text doesn't use, at {}", odd.len(), places.join(", ")), false);
    }
    let mut seen: Vec<String> = Vec::new();
    for (what, place, block) in skipped {
        if !seen.contains(&what) {
            doc.problem(place, block, tf!("AppleWorks' {} aren't carried over (the first is here).", what), false);
            seen.push(what);
        }
    }
    doc.blocks = b.finish();
    doc.problems.sort_by_key(|p| p.at);
    Ok(doc)
}

/// A line ends in a carriage return: a paragraph, or a line of the header or footer being held.
fn end_line(b: &mut Builder, capture: &mut Option<Capture>, align: Align) {
    match capture {
        Some(held) => held.lines.push(std::mem::take(&mut held.current)),
        None => {
            b.align = align;
            b.end_paragraph();
        }
    }
}

fn close(b: &mut Builder, mut held: Capture) {
    if !held.current.is_empty() {
        held.lines.push(std::mem::take(&mut held.current));
    }
    let text = held.lines.iter().map(|l| l.trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" / ");
    b.block(if held.footer { Block::Footer(text) } else { Block::Header(text) });
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::legacy_docs::{Target, to_text};

    /// A 300-byte header as AppleWorks 3.0 writes it: zeros, 79 at byte 4, a tab ruler, save format 30.
    pub fn header() -> Vec<u8> {
        let mut h = vec![0u8; HEADER];
        h[4] = 79;
        for (i, c) in h[5..85].iter_mut().enumerate() {
            *c = if i % 5 == 0 { b'<' } else { b'=' };
        }
        h[SAVE_FORMAT] = 30;
        h
    }

    /// A text line record: its data byte, code 0, where it ends on the screen, its length with the carriage return flag.
    pub fn text(body: &[u8], carriage_return: bool) -> Vec<u8> {
        // After the data and code come the screen position of the line's end and the count with the return flag.
        let mut r = vec![body.len() as u8 + 2, 0, 0, body.len() as u8 | if carriage_return { 0x80 } else { 0 }];
        r.extend_from_slice(body);
        r
    }

    pub fn command(code: u8, value: u8) -> Vec<u8> {
        vec![value, code]
    }

    /// A document with a header, a centred title, bold and underlined words, a wrapped paragraph, a blank line, a
    /// footer and a page break, and an inverse character.
    pub fn sample() -> Vec<u8> {
        let mut f = header();
        // AppleWorks 3.0 and later: two bytes before the first record.
        f.extend([0, 0]);
        f.extend(command(CMD_HEADER, 0));
        f.extend(text(b"Letters", true));
        f.extend(command(CMD_HEADER_END, 0));
        f.extend(command(CMD_CENTRE, 0));
        f.extend(text(b"Dear Mum", true));
        f.extend(command(CMD_UNJUSTIFY, 0));
        f.extend(command(0xD9, 10));
        f.extend(text(b"This is the first line of a paragraph that wraps, and it has \x01bold\x02 and ", false));
        f.extend(text(b"\x07underlined\x08 words, a caf\x16tab and a price of \x0b10.", true));
        f.extend(command(CR_LINE, 0));
        f.extend(text(b"Second paragraph, with H2\x05O\x06 and 10\x03th\x04.", true));
        f.extend(command(CMD_NEW_PAGE, 0));
        f.extend(text(b"After the page break", true));
        f.extend(command(CMD_FOOTER, 0));
        f.extend(text(b"Page \x09", true));
        f.extend(command(CMD_FOOTER_END, 0));
        f.extend([0xFF, 0xFF]);
        f
    }

    #[test]
    fn appleworks_text_styles_and_layout() {
        let bytes = sample();
        let (confidence, why) = probe("LETTER.awp", &bytes).unwrap();
        assert_eq!(confidence, Confidence::High, "{why}");
        assert!(why.contains("$FFFF") && why.contains("awp"), "{why}");
        let doc = read(&bytes).unwrap();
        assert_eq!(doc.blocks[0], Block::Header("Letters".into()));
        let text = to_text(&doc);
        assert!(text.contains("Dear Mum\n"), "{text}");
        // The wrapped line was joined with the space it ended in, and the next line began with one of its own.
        assert!(text.contains("it has bold and underlined words, a caf\ttab and a price of \u{A0}10.\n"), "{text}");
        assert!(text.contains("\n\nSecond paragraph"), "a carriage return line is a blank line: {text}");
        assert!(doc.blocks.iter().any(|b| matches!(b, Block::PageBreak)));
        assert_eq!(doc.blocks.last(), Some(&Block::Footer("Page #".into())));
        assert!(doc.blocks.iter().any(|b| matches!(b, Block::Paragraph { align: Align::Centre, .. })));
        let rtf = Target::Rtf.write(&doc);
        assert!(rtf.contains("{\\b bold}") && rtf.contains("{\\ul underlined}"), "{rtf}");
        assert!(doc.notes.iter().any(|n| n.contains("margin, paper size") && n.contains("At byte 0x")), "{:?}", doc.notes);
    }

    #[test]
    fn runs_know_their_bytes() {
        let bytes = sample();
        let doc = read(&bytes).unwrap();
        let bold = doc.blocks.iter().find_map(|b| match b {
            Block::Paragraph { runs, .. } => runs.iter().find(|r| r.style.bold),
            _ => None,
        });
        let (a, z) = bold.unwrap().src.unwrap();
        assert_eq!(&bytes[a..z], b"bold");
    }

    #[test]
    fn older_headers_without_the_two_skipped_bytes_are_read_too() {
        let mut f = header();
        f[SAVE_FORMAT] = 0;
        f[5] = b'|';
        f.extend(text(b"Just a line, as AppleWorks 2 kept it.", true));
        f.extend([0xFF, 0xFF]);
        assert_eq!(probe("x", &f).unwrap().0, Confidence::High);
        assert_eq!(to_text(&read(&f).unwrap()), "Just a line, as AppleWorks 2 kept it.\n");
    }

    #[test]
    fn inverse_and_mouse_text_are_shown_and_noted() {
        let mut f = header();
        f.extend([0, 0]);
        f.extend(text(&[b'a', 0xC1, 0x81, 0xE1, 0xA1, b'b'], true));
        f.extend([0xFF, 0xFF]);
        let doc = read(&f).unwrap();
        let shown = to_text(&doc);
        assert_eq!(shown, "a\u{25AF}Aa!b\n", "{shown:?}");
        assert!(doc.notes.iter().any(|n| n.contains("MouseText")) && doc.notes.iter().any(|n| n.contains("inverse")), "{:?}", doc.notes);
    }

    #[test]
    fn cut_short_files_keep_what_came_before() {
        let mut bytes = sample();
        bytes.truncate(bytes.len() - 20);
        let (confidence, _) = probe("x", &bytes).unwrap();
        assert_eq!(confidence, Confidence::Medium);
        let doc = read(&bytes).unwrap();
        assert!(to_text(&doc).contains("Dear Mum"));
        assert!(doc.problems.iter().any(|p| p.stopped));
    }

    #[test]
    fn other_files_are_not_taken_for_appleworks() {
        assert_eq!(probe("a.txt", &[b'x'; 400]), None);
        assert_eq!(probe("a", &[0u8; 400]), None);
        // A header with 79 at byte 4 but no tab ruler.
        let mut f = vec![0u8; 400];
        f[4] = 79;
        assert_eq!(probe("a", &f), None);
        // An Applesoft program as ProDOS keeps it: tokens, not a header.
        assert_eq!(probe("a.bas", &[0x0B, 0x08, 0x0A, 0x00, 0xBA, 0x22, 0x48, 0x49, 0x22, 0x00, 0x00, 0x00]), None);
        assert!(read(&[1, 2, 3]).is_err());
    }

    #[test]
    fn nothing_panics_on_truncations_or_random_bytes() {
        let bytes = sample();
        for n in 0..bytes.len() {
            let _ = probe("x", &bytes[..n]);
            let _ = read(&bytes[..n]);
        }
        let mut seed = 0x1234_5678u32;
        for _ in 0..300 {
            let mut f = header();
            f.extend([0, 0]);
            for _ in 0..200 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                f.push((seed >> 24) as u8);
            }
            let _ = probe("x", &f);
            let _ = read(&f);
        }
    }
}
