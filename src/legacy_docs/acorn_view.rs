//! Acorn VIEW documents, from the BBC Micro and the Electron (Acornsoft's word processor, designed by Protechnic).
//!
//! What this reads is described by two sources, neither of them code that's copied here:
//! - Acornsoft's *View Guide* (the printed manual, scanned at acorn.huininga.nl/pub/docs/manuals/Acornsoft/), which
//!   lists the stored commands (TM PL HE HM DH CE RJ LJ DM EM SR PE OP EP LM LS CO HT FO DF FM BM TS), says that
//!   Highlight 1 and 2 are in the default printer driver underline and bold (codes 128 and 129), and describes rulers
//!   made of `.` `*` `>` `<` characters.
//! - David Given's reverse engineering of VIEW (github.com/davidgiven/view, FORMAT.md, all CC0), which gives the
//!   bytes: lines end in &0D, the file ends in &00, a line starting &80 is a stored command (two capital letters and
//!   its argument), a line starting &81 is a ruler, and &1C and &1D in text switch Highlight 1 and 2.
//!
//! No real VIEW document was among the disk images Limoniter had to test with, so the byte values for highlights,
//! and the reading of the guide's page layout commands, are as those two sources give them and not checked against
//! a file from a real VIEW. The BBC's character set is ASCII except that &60 is the pound sign.

use super::{Align, Block, Builder, Confidence, Doc};
use crate::i18n::{tf, tr};

/// A stored command line: &80, two capital letters, then anything.
fn command_at(line: &[u8]) -> bool {
    line.len() >= 3 && line[0] == 0x80 && line[1].is_ascii_uppercase() && line[2].is_ascii_uppercase()
}

/// The lines of a file: each ends in &0D, and the file ends in &00 if the writer was VIEW.
fn lines(bytes: &[u8]) -> Vec<(usize, &[u8])> {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    let mut out = Vec::new();
    let mut start = 0;
    while start < end {
        let stop = bytes[start..end].iter().position(|b| *b == 0x0D).map_or(end, |n| start + n);
        out.push((start, &bytes[start..stop]));
        start = stop + 1;
    }
    out
}

/// What this file looks like to the VIEW reader, and why.
pub fn probe(bytes: &[u8]) -> Option<(Confidence, String)> {
    if bytes.len() < 4 || bytes.len() > super::MOST_OPENED_BYTES {
        return None;
    }
    let all = lines(bytes);
    if all.is_empty() {
        return None;
    }
    let mut commands = 0;
    let mut rulers = 0;
    let mut highlights = 0;
    // A few bytes VIEW's character set doesn't have are allowed, as real documents have them; many mean it isn't one.
    let mut odd = 0;
    for (_, line) in &all {
        let text = match line.first() {
            Some(0x80) if command_at(line) => {
                // A command's argument is plain characters, or the pound sign and the tab.
                odd += line[3..].iter().filter(|c| !matches!(c, 0x09 | 0x20..=0x7E)).count();
                commands += 1;
                continue;
            }
            Some(0x81) => {
                rulers += 1;
                // A ruler is made of its few characters and nothing else.
                if line[1..].iter().any(|c| !matches!(c, b'.' | b'*' | b'>' | b'<' | b' ')) {
                    return None;
                }
                continue;
            }
            _ => *line,
        };
        for &c in text {
            match c {
                0x1C | 0x1D => highlights += 1,
                0x09 | 0x0B | 0x10 | 0x1A | 0x20..=0x7E => {}
                _ => odd += 1,
            }
        }
    }
    if odd * 50 > bytes.len() {
        return None;
    }
    let ends_in_nul = bytes.last() == Some(&0);
    if commands > 0 {
        let why = tf!("{} stored command line(s) starting &80, lines ending &0D", commands);
        return Some((Confidence::High, why));
    }
    if rulers > 0 {
        return Some((Confidence::Medium, tf!("{} ruler line(s) starting &81, lines ending &0D", rulers)));
    }
    if highlights > 0 && ends_in_nul {
        return Some((Confidence::Medium, tr("highlight codes &1C or &1D in lines ending &0D, and a final &00").into()));
    }
    None
}

/// One character as the BBC shows it.
fn character(c: u8) -> Option<char> {
    match c {
        0x60 => Some('\u{A3}'),
        0x20..=0x7E => Some(char::from(c)),
        _ => None,
    }
}

pub fn read(bytes: &[u8]) -> Doc {
    let mut doc = Doc { format: "Acorn VIEW".into(), ..Doc::default() };
    let mut b = Builder { width: 1, ..Builder::default() };
    let mut centre_next = false;
    let mut ignored: Vec<(String, usize, usize)> = Vec::new();
    let mut note_ignored = |name: &str, at: usize, block: usize| match ignored.iter().position(|(n, _, _)| n == name) {
        Some(_) => {}
        None => ignored.push((name.to_string(), at, block)),
    };
    let mut rulers = 0;
    for (start, line) in lines(bytes) {
        if command_at(line) {
            let name = String::from_utf8_lossy(&line[1..3]).into_owned();
            let arg: String = line[3..].iter().filter_map(|c| character(*c)).collect::<String>().trim().to_string();
            match name.as_str() {
                "CE" if arg.is_empty() => centre_next = true,
                "CE" => {
                    b.align = Align::Centre;
                    b.at = Some(start + 3);
                    for c in arg.chars() {
                        b.push(c);
                    }
                    b.end_paragraph();
                }
                "PE" => b.block(Block::PageBreak),
                "OP" | "EP" => {
                    b.block(Block::PageBreak);
                    note_ignored(tr("odd and even page ejects (shown as plain page breaks)"), start, b.blocks_so_far());
                }
                "DH" => b.block(Block::Header(arg)),
                "DF" => b.block(Block::Footer(arg)),
                "TM" | "PL" | "LM" | "HM" | "FM" | "BM" | "TS" => note_ignored(tr("margins and page length"), start, b.blocks_so_far()),
                "LS" | "RJ" | "LJ" | "HE" | "FO" => note_ignored(tr("line spacing, justification and headers and footers switched on or off"), start, b.blocks_so_far()),
                "HT" => note_ignored(tr("the highlight settings for printers"), start, b.blocks_so_far()),
                "DM" | "EM" | "SR" => note_ignored(tr("macros and number registers"), start, b.blocks_so_far()),
                "CO" => {}
                _ => note_ignored(tr("stored commands VIEW's guide doesn't list"), start, b.blocks_so_far()),
            }
            continue;
        }
        if line.first() == Some(&0x81) {
            rulers += 1;
            if rulers == 1 {
                note_ignored(tr("rulers (margins and tab stops)"), start, b.blocks_so_far());
            }
            continue;
        }
        if centre_next {
            b.align = Align::Centre;
            centre_next = false;
        }
        let mut unknown: Vec<usize> = Vec::new();
        for (i, &c) in line.iter().enumerate() {
            b.at = Some(start + i);
            match c {
                0x1C => b.style.underline = !b.style.underline,
                0x1D => b.style.bold = !b.style.bold,
                0x09 => b.push('\t'),
                0x0B | 0x10 => b.push(' '),
                // A space put in to justify a line, which is only a space where there's none beside it.
                0x1A => {
                    if !b.current().ends_with(' ') && !b.current().is_empty() {
                        b.push(' ');
                    }
                }
                c => match character(c) {
                    Some(ch) => b.push(ch),
                    None => {
                        unknown.push(start + i);
                        b.push('\u{FFFD}');
                    }
                },
            }
        }
        if let Some(first) = unknown.first() {
            let block = b.blocks_so_far();
            let places: Vec<String> = unknown.iter().take(8).map(|at| format!("0x{at:X}")).collect();
            doc.problem(*first, block.saturating_sub(1), tf!("{} byte(s) VIEW's character set doesn't have, shown as \u{FFFD}, at {}", unknown.len(), places.join(", ")), false);
        }
        b.end_paragraph();
    }
    for (what, at, block) in ignored {
        doc.problem(at, block, tf!("VIEW's {} aren't carried over (the first is here).", what), false);
    }
    doc.blocks = b.finish();
    doc.problems.sort_by_key(|p| p.at);
    doc
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::legacy_docs::{Target, to_text};

    /// A VIEW file as the format notes give it: a ruler, text lines, commands, and the final &00.
    pub fn sample() -> Vec<u8> {
        let mut f = Vec::new();
        f.extend(b"\x81.>*.......*.......*<\r");
        f.extend(b"\x80DH Letter to Dad\r");
        f.extend(b"\x80CE Dear Dad\r");
        f.extend(b"This is \x1Dbold\x1D and \x1Cunder\x1C, for \x605.\r");
        f.extend(b"\x80PE\r");
        f.extend(b"\x80TM 4\r");
        f.extend(b"Page two\r\0");
        f
    }

    #[test]
    fn view_text_highlights_commands_and_the_pound_sign() {
        let bytes = sample();
        let (confidence, why) = probe(&bytes).unwrap();
        assert_eq!(confidence, Confidence::High);
        assert!(why.contains("stored command"), "{why}");
        let doc = read(&bytes);
        assert_eq!(to_text(&doc), "Dear Dad\nThis is bold and under, for \u{A3}5.\n\u{C}Page two\n");
        assert_eq!(doc.blocks[0], Block::Header("Letter to Dad".into()));
        assert!(matches!(&doc.blocks[1], Block::Paragraph { align: Align::Centre, .. }));
        let rtf = Target::Rtf.write(&doc);
        assert!(rtf.contains("{\\b bold}") && rtf.contains("{\\ul under}"));
        assert!(doc.notes.iter().any(|n| n.contains("margins and page length") && n.contains("At byte 0x")), "{:?}", doc.notes);
    }

    #[test]
    fn runs_know_their_bytes() {
        let bytes = sample();
        let doc = read(&bytes);
        let Block::Paragraph { runs, .. } = &doc.blocks[2] else { panic!("{:?}", doc.blocks) };
        let bold = runs.iter().find(|r| r.style.bold).unwrap();
        let (a, z) = bold.src.unwrap();
        assert_eq!(&bytes[a..z], b"bold");
    }

    #[test]
    fn view_is_not_taken_from_other_files() {
        assert_eq!(probe(b"Just some text.\r\nWith lines.\r\n"), None);
        assert_eq!(probe(&[0u8; 64]), None);
        assert_eq!(probe(b"\x80CE x\xFE\xFE\xFF\r"), None);
        // A tokenised BBC BASIC program.
        assert_eq!(probe(&[0x0D, 0, 10, 20, 0xE5, 0x8D, 0x54, 0x4A, 0x40, b':', 0xF1, b'"', b'H', b'I', 0x0D, 0xFF]), None);
        // Rulers alone are only medium.
        assert_eq!(probe(b"\x81.>....<\rhello\r\0").unwrap().0, Confidence::Medium);
    }

    #[test]
    fn unknown_bytes_are_listed_with_their_places() {
        let doc = read(b"\x80CE\rabc\xC3def\r\0");
        assert!(doc.problems.iter().any(|p| p.at == 7 || p.text.contains("0x7")), "{:?}", doc.problems);
        assert!(doc.notes.iter().any(|n| n.contains("At byte 0x7")), "{:?}", doc.notes);
    }
}
