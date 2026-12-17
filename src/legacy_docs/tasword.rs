//! Tasword text files, from the ZX Spectrum (Tasman Software's word processor): Tasword Two and Tasword Three.
//!
//! What the file is, and what can and can't be told from its bytes:
//! - **The bytes are the text buffer and nothing else.** Tasword Two keeps its text file in memory as lines of 64
//!   bytes from 32000 (&7D00), each padded with spaces (the manual says up to 320 lines). Both were seen by running the
//!   real program (Tasword Two, from the public Spectrum archives, in Limoniter's own Spectrum: typed text appears at
//!   &7D00 as 64-byte lines padded with spaces), and by the "Tasword Tutor" text file on that same tape, a CODE file
//!   whose header says 32000 and 19200 bytes, which is 300 whole lines, every byte &20 to &7F. There is no header, no
//!   length field and no end mark: a file is any number of whole 64-byte lines.
//! - **Tasword Three is not read as a separate format.** Its program can't be run without Interface 1 (the tape version
//!   stops with "Invalid I/O device"), and the manual says it compacts the text file before saving and allows lines up
//!   to 128 characters, so its saved files may well differ. None was seen, so nothing here claims to read them; a Three
//!   file that happens to be whole 64-byte lines padded with spaces would be read as Two's are.
//! - **There are no paragraph marks.** ENTER in Tasword only moves the cursor to the start of the next line, so the
//!   file can't say where a paragraph ends. The manual says how Tasword itself decides, for its own "reform" command:
//!   "the end of the paragraph is detected by the occurrence of a blank or an indented line". This reader uses that and
//!   one more fact about word wrap: Tasword wraps a line only when the next word won't fit in the 64 columns, so a line
//!   that stops short of the right edge by less than the first word of the line after it was wrapped, and one that stops
//!   short by more was ended by ENTER. A line is joined to the next only when it passes that test, the next line isn't
//!   blank or indented, and it isn't one of Tasword's marker lines. Anything else starts a new paragraph. This is an
//!   inference and is said to be one in the notes; a poem or a list whose short lines happen to fill the width is
//!   joined, and a paragraph whose lines were set with other margins may be split.
//! - **Characters** are the Spectrum's: &20 to &7F as ASCII except &60 (the pound sign) and &7F (the copyright sign),
//!   and &80 to &8F the block graphics, drawn here as the characters Unicode has for them. Codes above &8F (the
//!   graphics Tasword uses for printer control codes, and the user-defined ones) have no Unicode character and are noted.
//! - **Nothing is stored for styles, pages or margins in the text file.** Bold, underline and the rest are printer
//!   control codes typed by the user as graphics symbols, whose meaning depends on the user's printer settings; they are
//!   not carried over. Margins, tabs and the printer codes are in the program, not the file.
//!
//! The container is read by Limoniter's own TAP and TZX reader (a text file saved to tape is a CODE block, which the
//! image browser hands out as a `.code` file of just its bytes), and the Microdrive, Opus and Disciple files of
//! Tasword Three by the readers for those images.

use super::{Builder, Confidence, Doc};
use crate::i18n::{tf, tr};

/// A line of Tasword's text file, in columns.
pub const WIDTH: usize = 64;
/// The fewest lines of text for the probe to say Medium: a shorter file could be any block of padded lines.
const MEDIUM_LINES: usize = 10;

/// The Spectrum character for a code, if Unicode has one.
fn spectrum_char(c: u8) -> Option<char> {
    match c {
        0x20..=0x5F | 0x61..=0x7E => Some(char::from(c)),
        0x60 => Some('\u{A3}'),
        0x7F => Some('\u{A9}'),
        0x80..=0x8F => {
            // The block graphics: bit 0 top right, 1 top left... as the Spectrum draws them (bit 0 is lower right).
            const BLOCKS: [char; 16] = [' ', '\u{259D}', '\u{2598}', '\u{2580}', '\u{2597}', '\u{2590}', '\u{259A}', '\u{259C}', '\u{2596}', '\u{259E}', '\u{258C}', '\u{259B}', '\u{2584}', '\u{259F}', '\u{2599}', '\u{2588}'];
            Some(BLOCKS[usize::from(c - 0x80)])
        }
        _ => None,
    }
}

/// How the lines of a file read: how many, and what part is text.
struct Shape {
    lines: usize,
    /// The lines that aren't blank, counted to the last of them.
    used: usize,
}

fn shape(bytes: &[u8]) -> Option<Shape> {
    if bytes.len() < WIDTH || !bytes.len().is_multiple_of(WIDTH) || bytes.len() > super::MOST_OPENED_BYTES {
        return None;
    }
    let lines = bytes.len() / WIDTH;
    let blank = |line: &[u8]| line.iter().all(|c| matches!(c, 0x20 | 0x00));
    let used = bytes.chunks(WIDTH).rposition(|line| !blank(line)).map_or(0, |i| i + 1);
    Some(Shape { lines, used })
}

/// What the Tasword reader makes of a file's bytes, and why. It's never sure: the file has no mark of its own.
pub fn probe(name: &str, bytes: &[u8]) -> Option<(Confidence, String)> {
    let shape = shape(bytes)?;
    if shape.used == 0 {
        return None;
    }
    let text = &bytes[..shape.used * WIDTH];
    // Mostly printable Spectrum characters, with spaces; the codes above &8F and below &20 are rare in text.
    let printable = text.iter().filter(|c| matches!(c, 0x20..=0x7F)).count();
    let spaces = text.iter().filter(|c| **c == 0x20).count();
    let odd = text.iter().filter(|c| **c < 0x20 || **c > 0x8F).count();
    if printable * 100 < text.len() * 97 || spaces * 6 < text.len() || odd * 50 > text.len() {
        return None;
    }
    // Lines of 64 padded with spaces: most lines end in a space or in the last column of a wrapped line.
    let padded = bytes.chunks(WIDTH).take(shape.used).filter(|line| line[WIDTH - 1] == 0x20).count();
    if padded * 3 < shape.used {
        return None;
    }
    let ending = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    let named = matches!(ending.as_str(), "code" | "bin" | "tas" | "") || name.to_lowercase().contains("text");
    let why = tf!("{} lines of {} bytes padded with spaces and nothing else but characters; Tasword Two's text files have no mark of their own", shape.lines, WIDTH);
    // Whole lines of padded text are all there is to go on, so this is only ever a suspicion.
    if shape.used >= MEDIUM_LINES && named {
        Some((Confidence::Medium, why))
    } else {
        Some((Confidence::Low, why))
    }
}

pub fn read(bytes: &[u8]) -> Doc {
    let mut doc = Doc { format: "Tasword".into(), ..Doc::default() };
    let usable = bytes.len() / WIDTH * WIDTH;
    if usable < bytes.len() {
        doc.problem(usable, 0, tf!("The file's length isn't a whole number of {}-byte lines; the last {} byte(s) are left out.", WIDTH, bytes.len() - usable), false);
    }
    read_lines(&bytes[..usable], doc)
}

fn read_lines(bytes: &[u8], mut doc: Doc) -> Doc {
    let lines: Vec<&[u8]> = bytes.as_chunks::<WIDTH>().0.iter().map(|line| line.as_slice()).collect();
    let used = lines.iter().rposition(|line| !line.iter().all(|c| matches!(c, 0x20 | 0x00))).map_or(0, |i| i + 1);
    let mut b = Builder { width: 1, ..Builder::default() };
    let mut unknown: Vec<(usize, u8)> = Vec::new();
    let mut joined = 0usize;
    for (n, line) in lines.iter().take(used).enumerate() {
        let start = n * WIDTH;
        let blank = line.iter().all(|c| matches!(c, 0x20 | 0x00));
        if blank {
            b.end_paragraph();
            continue;
        }
        // The text of the line, without the padding.
        let end = line.iter().rposition(|c| !matches!(c, 0x20 | 0x00)).map_or(0, |i| i + 1);
        for (i, c) in line[..end].iter().copied().enumerate() {
            b.at = Some(start + i);
            match spectrum_char(c) {
                Some(ch) => b.push(ch),
                None => {
                    unknown.push((start + i, c));
                    b.push('\u{FFFD}');
                }
            }
        }
        // Whether this line goes on into the next, by Tasword's own rules for where a paragraph ends.
        let next = lines.get(n + 1).filter(|_| n + 1 < used);
        let wraps = next.is_some_and(|next| {
            let indented = next[0] == 0x20;
            let first_word = next.iter().take_while(|c| **c != 0x20 && **c != 0).count();
            !indented && first_word > 0 && !marker_line(next) && !marker_line(line) && end + 1 + first_word > WIDTH
        });
        if wraps {
            b.at = Some(start + end);
            b.push(' ');
            joined += 1;
        } else {
            b.end_paragraph();
        }
    }
    doc.blocks = b.finish();
    if let Some(first) = unknown.first().map(|(at, _)| *at) {
        let mut codes: Vec<String> = unknown.iter().map(|(_, c)| format!("&{c:02X}")).collect();
        codes.sort();
        codes.dedup();
        doc.problem(first, 0, tf!("{} character(s) with no Unicode equivalent (printer-control and user-defined graphics): {}.", unknown.len(), codes.into_iter().take(8).collect::<Vec<_>>().join(" ")), false);
    }
    doc.notes.push(tf!("Tasword's text file has no paragraph marks. {} line(s) were joined to the next because the next line's first word would not have fitted in {} columns, as Tasword's own word wrap works; every other line end, blank line and indented line starts a new paragraph. This is an inference from the bytes, not something the file says.", joined, WIDTH));
    doc.notes.push(tr("Styles, margins, tabs and printer codes are kept by the program, not by the text file, and are not carried over.").into());
    doc
}

/// Tasword's marker lines (large printing on and off, block beginning and end) are lines of one repeated symbol.
fn marker_line(line: &[u8]) -> bool {
    let first = line[0];
    first > 0x8F && line.iter().all(|c| *c == first)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::legacy_docs::{Block, to_text};

    /// Lines of text as Tasword keeps them: each padded with spaces to 64 columns, the rest blank, `total` lines in all.
    pub fn lines(texts: &[&str], total: usize) -> Vec<u8> {
        let mut out = Vec::new();
        for text in texts {
            let mut line: Vec<u8> = text.chars().map(|c| if c == '\u{A3}' { 0x60 } else { c as u8 }).collect();
            assert!(line.len() <= WIDTH, "{text}");
            line.resize(WIDTH, b' ');
            out.extend(line);
        }
        out.resize(total * WIDTH, b' ');
        out
    }

    /// A line set justified to the full 64 columns, as Tasword does: extra spaces put between the words.
    fn justified(text: &str) -> String {
        let words: Vec<&str> = text.split(' ').collect();
        let mut line = words.join(" ");
        let mut gap = 0;
        while line.len() < WIDTH {
            let at = line.match_indices(' ').nth(gap % (words.len() - 1)).unwrap().0;
            line.insert(at, ' ');
            gap += 1;
        }
        line
    }

    /// A text file: a heading, a paragraph wrapped over four lines, a blank line, an indented paragraph of two lines,
    /// two short lines ended by ENTER, and a justified line that fills all 64 columns and goes on.
    pub fn sample() -> Vec<u8> {
        let full = justified("This line is set justified so it fills every column and");
        lines(
            &[
                "A LETTER HOME",
                "",
                "Dear Mum, I am writing to tell you that the weather here has",
                "been dreadful all week, so I have stayed in and spent most of",
                "the money you sent me. It cost \u{A3}5 for a tin of beans, and a",
                "magazine was more.",
                "",
                "   Second paragraph, indented by three spaces, which wraps once",
                "on this line.",
                "Short line one.",
                "Short line two.",
                &full,
                "then it carries on here.",
            ],
            40,
        )
    }

    #[test]
    fn lines_are_joined_only_where_tasword_would_have_wrapped_them() {
        let doc = read(&sample());
        let text = to_text(&doc);
        let paragraphs: Vec<&str> = text.lines().collect();
        assert_eq!(paragraphs[0], "A LETTER HOME");
        assert!(paragraphs.contains(&"Dear Mum, I am writing to tell you that the weather here has been dreadful all week, so I have stayed in and spent most of the money you sent me. It cost \u{A3}5 for a tin of beans, and a magazine was more."), "{text}");
        // An indented line starts a paragraph; the short lines stay apart.
        assert!(paragraphs.iter().any(|p| p.starts_with("   Second paragraph") && p.ends_with("this line.")), "{text}");
        assert!(paragraphs.contains(&"Short line one.") && paragraphs.contains(&"Short line two."), "{text}");
        // The justified line keeps its spaces and is joined to the one after it.
        assert!(paragraphs.iter().any(|p| p.starts_with("This ") && p.contains("   line")) && paragraphs.iter().any(|p| p.ends_with("then it carries on here.")), "{text}");
        assert!(doc.notes.iter().any(|n| n.contains("no paragraph marks") && n.contains("inference")));
    }

    #[test]
    fn runs_know_their_bytes() {
        let bytes = sample();
        let doc = read(&bytes);
        let first = doc.blocks.iter().find_map(|b| match b {
            Block::Paragraph { runs, .. } => runs.first(),
            _ => None,
        });
        let (a, z) = first.unwrap().src.unwrap();
        assert_eq!(&bytes[a..z], b"A LETTER HOME");
    }

    #[test]
    fn the_probe_is_never_better_than_medium() {
        let bytes = sample();
        let (confidence, why) = probe("LETTER.code", &bytes).unwrap();
        assert_eq!(confidence, Confidence::Medium, "{why}");
        assert!(why.contains("40 lines") && why.contains("no mark of their own"), "{why}");
        // A short file, or one with another ending, is only low; one that isn't whole lines isn't taken.
        let (confidence, _) = probe("x.code", &bytes[..64 * 5]).unwrap();
        assert_eq!(confidence, Confidence::Low);
        assert_eq!(probe("x.scr", &bytes).unwrap().0, Confidence::Low);
        let mut ragged = bytes.clone();
        ragged.extend([b' '; 3]);
        assert_eq!(probe("x", &ragged), None);
    }

    #[test]
    fn other_files_are_not_taken_for_tasword() {
        assert_eq!(probe("a", &[0u8; 6400]), None);
        assert_eq!(probe("a", &vec![b' '; 6400]), None);
        // Random bytes, a Spectrum screen, a BASIC program.
        let mut x = 0x1357_9BDFu32;
        let random: Vec<u8> = (0..6400).map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 24) as u8
        }).collect();
        assert_eq!(probe("a", &random), None);
        let screen: Vec<u8> = (0..6912u32).map(|i| (i * 7 % 251) as u8).collect();
        assert_eq!(probe("a.scr", &screen), None);
        let mut basic = vec![0x00, 0x0A, 0x0C, 0x00, 0xF5, 0x22, 0x48, 0x49, 0x22, 0x0D];
        basic.resize(640, 0x0D);
        assert_eq!(probe("a.bas", &basic), None);
    }

    #[test]
    fn truncated_and_random_files_never_panic() {
        let bytes = sample();
        for n in (0..bytes.len().min(1500)).step_by(7) {
            let _ = probe("a", &bytes[..n]);
            let _ = to_text(&read(&bytes[..n]));
        }
        let mut x = 0x2468_ACE0u32;
        for _ in 0..100 {
            let noise: Vec<u8> = (0..640).map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (x >> 24) as u8
            }).collect();
            let _ = to_text(&read(&noise));
        }
    }

    /// A real saved text file, kept by hand outside the repository: set TASWORD_SAMPLE to its path to check against.
    #[test]
    #[ignore]
    fn a_real_tasword_text_file() {
        let Ok(path) = std::env::var("TASWORD_SAMPLE") else { return };
        let bytes = std::fs::read(&path).unwrap();
        let (confidence, why) = probe(&path, &bytes).unwrap();
        let doc = read(&bytes);
        println!("{confidence:?} {why}\n{} blocks\n{}", doc.blocks.len(), to_text(&doc));
    }
}
