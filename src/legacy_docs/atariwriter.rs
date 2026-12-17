//! AtariWriter and AtariWriter Plus documents, from the Atari 8-bit computers (Atari DOS 2 files on ATR images).
//!
//! What this reads is described by Atari's own manuals, read as descriptions and not as code: *AtariWriter* (1982),
//! its *Reference Guide* text, and the *AtariWriter Plus* (1985) and *AtariWriter 80* manuals (all on the Internet
//! Archive and atarimania.com), which say how a document is kept and what each command is:
//! - A document is ATASCII text. A return (byte $9B) ends a paragraph; the editor's own wrapping isn't stored. AtariWriter
//!   Plus saves "the print formatting line at the top of the file" with the global settings (Atari's own words; AtariWriter
//!   called it the Print Formatting Block), and its "Save ASCII" leaves it out.
//! - Commands are control characters, typed as Control and a letter and kept as the byte 1 to 26, followed by a number
//!   for those that take one: B bottom margin, D paragraph spacing, G type font, I paragraph indentation, J justification,
//!   L left margin, M and N second left and right margins (double columns), O a printer code, Q the starting page
//!   number, R right margin, S line spacing, T top margin, W page wait, Y page length; C centre this line (twice, block
//!   it right), H and F the rest of the line is a header or footer (an `@` in it is the page number), E page eject, V the
//!   rest of the line names a file to print next, P marks a paragraph.
//! - Print styles: underlining is inverse video (the character's top bit set); bold, and superscript and subscript, are
//!   arrow characters that start and stop them (left arrow for bold; up and down arrows, up first for superscript and
//!   down first for subscript), entered with the Select key. The values of those arrows' bytes ($1E for left, $1C up,
//!   $1D down, ATASCII's arrow graphics) are taken from ATASCII's table, not from a document.
//! - A command other than a print style affects the whole screen line it is on; a line of nothing but commands prints as
//!   a blank line.
//!
//! Not verified against real files: no AtariWriter document was among the images Limoniter had to test with and the
//! manuals don't give the bytes of the formatting line, so the formatting line is recognised by its being a first line
//! of nothing but command bytes and numbers. The elongated print mark, and what Plus writes before the text, aren't
//! known; they are noted when they turn up. The tests use documents built from the descriptions above.

use super::{Align, Block, Builder, Confidence, Doc};
use crate::i18n::{tf, tr};

const EOL: u8 = 0x9B;

/// The commands that carry a number and set something for the lines after them.
const SETTINGS: &[u8] = b"BDGIJLMNQRSTWY";

/// A control character's letter, if it is one (Control-A is 1).
fn letter(c: u8) -> Option<u8> {
    (1..=26).contains(&c).then(|| b'A' + c - 1)
}

/// A byte as the character it prints, with whether it's inverse (underlined). Controls and the top-bit codes of the
/// editor give none.
fn printed(c: u8) -> Option<(char, bool)> {
    let inverse = c >= 0x80;
    let base = c & 0x7F;
    let ch = match base {
        0x7F => '\t',
        0x20..=0x5F | 0x61..=0x7A | 0x7C => char::from(base),
        0x60 => '\u{2666}',
        0x7B => '\u{2660}',
        _ => return None,
    };
    Some((ch, inverse))
}

/// The first line made of nothing but commands and their numbers, if the file starts with one: its values written out.
fn formatting_line(bytes: &[u8]) -> Option<(usize, String)> {
    let end = bytes.iter().take(200).position(|c| *c == EOL)?;
    let line = &bytes[..end];
    let mut i = 0;
    let mut found: Vec<String> = Vec::new();
    while i < line.len() {
        match line[i] {
            b' ' => i += 1,
            c if letter(c).is_some_and(|l| SETTINGS.contains(&l)) => {
                let digits = line[i + 1..].iter().take_while(|d| d.is_ascii_digit()).count();
                if digits == 0 || digits > 4 {
                    return None;
                }
                let value = String::from_utf8_lossy(&line[i + 1..i + 1 + digits]).into_owned();
                found.push(format!("{}{}", char::from(letter(c)?), value));
                i += 1 + digits;
            }
            _ => return None,
        }
    }
    (found.len() >= 3).then(|| (end, found.join(" ")))
}

pub fn probe(bytes: &[u8]) -> Option<(Confidence, String)> {
    if bytes.len() < 12 || bytes.len() > super::MOST_OPENED_BYTES {
        return None;
    }
    let n = bytes.len();
    let eols = bytes.iter().filter(|c| **c == EOL).count();
    if eols == 0 {
        return None;
    }
    // Text, the commands' bytes and the top-bit forms of text; anything else must be rare.
    let odd = bytes.iter().filter(|&&c| c != EOL && c != 0x7F && letter(c).is_none() && !(0x1B..=0x1F).contains(&c) && printed(c).is_none()).count();
    let text = bytes.iter().filter(|c| c.is_ascii_alphabetic() || **c == b' ').count();
    if odd * 25 > n || text * 2 < n {
        return None;
    }
    // CR LF line ends and no return marks are another machine's text.
    if bytes.windows(2).filter(|w| w == b"\r\n").count() > eols {
        return None;
    }
    if let Some((_, values)) = formatting_line(bytes) {
        return Some((Confidence::High, tf!("ATASCII text whose first line is a print formatting line ({}) and returns that are byte $9B", values)));
    }
    // Commands further in: a letter's control byte and its number, or a header, footer or centre mark that starts a line.
    let mut commands = 0;
    let mut starts = true;
    for (i, &c) in bytes.iter().enumerate() {
        if let Some(l) = letter(c) {
            let numbered = SETTINGS.contains(&l) && bytes.get(i + 1).is_some_and(u8::is_ascii_digit);
            let line_mark = starts && matches!(l, b'C' | b'H' | b'F' | b'E' | b'V') && bytes.get(i + 1).is_some_and(|x| *x >= 0x20 || *x == EOL);
            if numbered || line_mark {
                commands += 1;
            }
        }
        starts = c == EOL || (starts && letter(c).is_some());
    }
    (commands >= 2).then(|| (Confidence::Medium, tf!("ATASCII text with {} AtariWriter command(s) (control characters and numbers) and returns that are byte $9B", commands)))
}

/// Which group of settings a command belongs to, for the notes.
fn setting_group(l: u8) -> String {
    match l {
        b'B' | b'T' | b'L' | b'R' | b'M' | b'N' | b'Y' => tr("margin and page length settings"),
        b'D' | b'S' | b'I' => tr("spacing and indentation settings"),
        b'G' => tr("type fonts"),
        b'J' => tr("justification settings"),
        b'W' => tr("page wait settings"),
        b'O' => tr("printer codes"),
        b'Q' => tr("page numbering settings"),
        _ => tr("other commands"),
    }
    .into()
}

#[derive(PartialEq)]
enum Mode {
    Body,
    Header,
    Footer,
}

pub fn read(bytes: &[u8]) -> Result<Doc, String> {
    if !bytes.contains(&EOL) && bytes.len() < 2 {
        return Err(tr("This isn't an AtariWriter document: it has no returns.").into());
    }
    let mut doc = Doc { format: "AtariWriter".into(), ..Doc::default() };
    let mut b = Builder { width: 1, ..Builder::default() };
    let mut skipped: Vec<(String, usize, usize)> = Vec::new();
    let mut odd: Vec<usize> = Vec::new();
    let mut inverse_control: Vec<usize> = Vec::new();
    let skip_first = formatting_line(bytes);
    if let Some((end, values)) = &skip_first {
        doc.problem(0, 0, tf!("The print formatting line at the top ({}) isn't shown; its settings aren't carried over.", values), false);
        let _ = end;
    }
    // Superscript or subscript, started by the up or down arrow.
    let mut raised: Option<bool> = None;
    let mut at = skip_first.as_ref().map_or(0, |(end, _)| end + 1);
    while at < bytes.len() {
        let line_end = bytes[at..].iter().position(|c| *c == EOL).map_or(bytes.len(), |n| at + n);
        let line = &bytes[at..line_end];
        let mut mode = Mode::Body;
        let (mut centre, mut eject, mut chain, mut text_seen) = (false, false, false, false);
        let mut held = String::new();
        let mut i = 0;
        while i < line.len() {
            let c = line[i];
            let place = at + i;
            b.at = Some(place);
            i += 1;
            if let Some(l) = letter(c).filter(|_| c < 0x80) {
                match l {
                    b'C' => {
                        if centre {
                            skipped.push((tr("lines blocked to the right").into(), place, b.blocks_so_far()));
                        }
                        centre = true;
                    }
                    b'H' => mode = Mode::Header,
                    b'F' => mode = Mode::Footer,
                    b'E' => eject = true,
                    b'V' => {
                        chain = true;
                        let name = String::from_utf8_lossy(&line[i..]).into_owned();
                        doc.problem(place, b.blocks_so_far(), tf!("This file chains to {} when printed, which isn't followed.", name.trim()), false);
                        i = line.len();
                    }
                    b'P' => skipped.push((tr("paragraph marks").into(), place, b.blocks_so_far())),
                    _ if SETTINGS.contains(&l) || l == b'O' => {
                        // The number after it belongs to it.
                        while i < line.len() && line[i].is_ascii_digit() {
                            i += 1;
                        }
                        skipped.push((setting_group(l), place, b.blocks_so_far()));
                    }
                    _ => odd.push(place),
                }
                continue;
            }
            match c {
                0x1E => b.style.bold = !b.style.bold,
                0x1C | 0x1D => {
                    let up = c == 0x1C;
                    match raised {
                        Some(was_up) if was_up != up => {
                            raised = None;
                            b.style.superscript = false;
                            b.style.subscript = false;
                        }
                        _ => {
                            raised = Some(up);
                            b.style.superscript = up;
                            b.style.subscript = !up;
                        }
                    }
                }
                0x1B => {
                    for ch in tr("[entry blank]").chars() {
                        b.push(ch);
                    }
                    text_seen = true;
                }
                0x80..=0x9A if letter(c & 0x7F).is_some() => {
                    inverse_control.push(place);
                    b.push('\u{FFFD}');
                }
                _ => match printed(c) {
                    Some((ch, inverse)) => {
                        text_seen = true;
                        match mode {
                            Mode::Body => {
                                b.style.underline = inverse;
                                b.push(ch);
                            }
                            _ => held.push(ch),
                        }
                    }
                    None => odd.push(place),
                },
            }
        }
        b.style.underline = false;
        match mode {
            Mode::Header => b.block(Block::Header(held.trim().to_string())),
            Mode::Footer => b.block(Block::Footer(held.trim().to_string())),
            Mode::Body if chain => {}
            Mode::Body if eject && !text_seen => b.block(Block::PageBreak),
            Mode::Body => {
                b.align = if centre { Align::Centre } else { Align::Left };
                b.end_paragraph();
            }
        }
        at = line_end + 1;
    }
    if let Some(first) = odd.first() {
        let places: Vec<String> = odd.iter().take(8).map(|p| format!("0x{p:X}")).collect();
        doc.problem(*first, 0, tf!("{} code(s) AtariWriter's text doesn't use, at {}", odd.len(), places.join(", ")), false);
    }
    if let Some(first) = inverse_control.first() {
        doc.problem(*first, 0, tf!("{} inverse control character(s), which are international characters or printer codes for the printer, are shown as a replacement mark.", inverse_control.len()), false);
    }
    let mut seen: Vec<String> = Vec::new();
    for (what, place, block) in skipped {
        if !seen.contains(&what) {
            doc.problem(place, block, tf!("AtariWriter's {} aren't carried over (the first is here).", what), false);
            seen.push(what);
        }
    }
    doc.blocks = b.finish();
    doc.problems.sort_by_key(|p| p.at);
    Ok(doc)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::legacy_docs::{Target, to_text};

    /// A control byte from its letter.
    fn ctrl(l: u8) -> u8 {
        l - b'A' + 1
    }

    /// A command and its number.
    fn cmd(l: u8, value: &str) -> Vec<u8> {
        let mut v = vec![ctrl(l)];
        v.extend(value.bytes());
        v
    }

    fn line(parts: &[&[u8]]) -> Vec<u8> {
        let mut l: Vec<u8> = parts.concat();
        l.push(EOL);
        l
    }

    /// A document with the formatting line, a header, a centred title, bold, underlined and raised text, a page eject
    /// and a footer.
    pub fn sample() -> Vec<u8> {
        let mut f = Vec::new();
        f.extend(line(&[&cmd(b'T', "12"), b" ", &cmd(b'B', "12"), b" ", &cmd(b'L', "10"), b" ", &cmd(b'R', "70"), b" ", &cmd(b'S', "2")]));
        f.extend(line(&[&[ctrl(b'H')], b"Dear Dad"]));
        f.extend(line(&[&[ctrl(b'C')], b"A Letter Home"]));
        f.extend(line(&[b"This is a longer paragraph with ", &[0x1E], b"bold", &[0x1E], b" words, ", &[b'u' | 0x80, b'n' | 0x80, b'd' | 0x80], b" and H", &[0x1D], b"2", &[0x1C], b"O and 10", &[0x1C], b"th", &[0x1D], b"."]));
        f.extend(line(&[]));
        f.extend(line(&[&cmd(b'L', "5"), b"A second paragraph, with a caf", b"e", b" and a ", &[0x7F], b"tab, a price of 10 pounds."]));
        f.extend(line(&[&[ctrl(b'E')]]));
        f.extend(line(&[b"After the page eject."]));
        f.extend(line(&[&[ctrl(b'F')], b"Page @"]));
        f
    }

    #[test]
    fn atariwriter_text_styles_and_layout() {
        let bytes = sample();
        let (confidence, why) = probe(&bytes).unwrap();
        assert_eq!(confidence, Confidence::High, "{why}");
        assert!(why.contains("T12 B12 L10 R70 S2"), "{why}");
        let doc = read(&bytes).unwrap();
        assert_eq!(doc.blocks[0], Block::Header("Dear Dad".into()));
        assert!(matches!(&doc.blocks[1], Block::Paragraph { align: Align::Centre, .. }));
        let text = to_text(&doc);
        assert!(text.contains("A Letter Home\nThis is a longer paragraph with bold words, und and H2O and 10th."), "{text}");
        assert!(text.contains("\n\nA second paragraph"), "a line of nothing is a blank line: {text}");
        assert!(text.contains("a \ttab, a price of 10 pounds."), "{text}");
        assert!(doc.blocks.iter().any(|b| matches!(b, Block::PageBreak)));
        assert_eq!(doc.blocks.last(), Some(&Block::Footer("Page @".into())));
        let rtf = Target::Rtf.write(&doc);
        assert!(rtf.contains("{\\b bold}") && rtf.contains("{\\ul und}") && rtf.contains("{\\sub 2}") || rtf.contains("\\sub"), "{rtf}");
        assert!(doc.notes.iter().any(|n| n.contains("At byte 0x0") && n.contains("print formatting line")), "{:?}", doc.notes);
        assert!(doc.notes.iter().any(|n| n.contains("margin and page length") && n.contains("At byte 0x")), "{:?}", doc.notes);
    }

    #[test]
    fn runs_know_their_bytes() {
        let bytes = sample();
        let doc = read(&bytes).unwrap();
        let found = doc.blocks.iter().find_map(|b| match b {
            Block::Paragraph { runs, .. } => runs.iter().find(|r| r.style.bold),
            _ => None,
        });
        let (a, z) = found.unwrap().src.unwrap();
        assert_eq!(&bytes[a..z], b"bold");
    }

    #[test]
    fn without_a_formatting_line_commands_in_the_text_make_it_medium() {
        let mut f = Vec::new();
        f.extend(line(&[&[ctrl(b'C')], b"A centred title for the page"]));
        f.extend(line(&[&cmd(b'L', "5"), b"Some words of text, long enough to be a paragraph of a letter."]));
        f.extend(line(&[b"And a last paragraph with nothing else in it at all."]));
        let (confidence, _) = probe(&f).unwrap();
        assert_eq!(confidence, Confidence::Medium);
        assert_eq!(to_text(&read(&f).unwrap()).lines().count(), 3);
    }

    #[test]
    fn a_chained_file_and_printer_codes_are_noted() {
        let mut f = line(&[&cmd(b'B', "12"), &cmd(b'T', "12"), &cmd(b'L', "10"), &cmd(b'R', "70")]);
        f.extend(line(&[b"Text of the first part, long enough to look like a paragraph."]));
        f.extend(line(&[&[ctrl(b'V')], b"D:REPORT.002"]));
        let doc = read(&f).unwrap();
        assert!(doc.notes.iter().any(|n| n.contains("D:REPORT.002")), "{:?}", doc.notes);
        assert!(!to_text(&doc).contains("REPORT"));
    }

    #[test]
    fn other_files_are_not_taken_for_atariwriter() {
        // Plain ATASCII text has no commands, so it stays text.
        let plain = b"Just some plain Atari text, one line\x9bAnd another line of it, quite long\x9b";
        assert_eq!(probe(plain), None);
        assert_eq!(probe(b"Plain DOS text, with lines.\r\nAnother line of it here.\r\n"), None);
        assert_eq!(probe(&[0u8; 100]), None);
        // An Atari BASIC program, tokenised: no returns, and bytes that aren't text.
        let basic = [0, 0, 0x10, 0x00, 0x24, 0x00, 0x2A, 0x00, 0x1D, 0x05, 0x05, 0x3E, 0xA1, 0x3C, 0xA1, 0x19, 0x00, 0x0A, 0x14, 0x08, 0x00, 0x00, 0x16, 0x20, 0x00, 0x00];
        assert_eq!(probe(&basic), None);
        // The same commands on a CR LF machine are not AtariWriter's returns.
        assert_eq!(probe(b"\x02\x31\x32 \x03heading\r\n\x0c10text text text text text\r\n"), None);
    }

    #[test]
    fn nothing_panics_on_truncations_or_random_bytes() {
        let bytes = sample();
        for n in 0..bytes.len() {
            let _ = probe(&bytes[..n]);
            let _ = read(&bytes[..n]);
        }
        let mut seed = 0xACE1_u32;
        for _ in 0..300 {
            let mut f = Vec::new();
            for _ in 0..200 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                f.push((seed >> 24) as u8);
            }
            let _ = probe(&f);
            let _ = read(&f);
        }
    }
}
