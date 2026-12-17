//! SpeedScript documents, from the Commodore 64 (and the VIC-20, whose files are the same).
//!
//! What this reads is described by COMPUTE!'s Gazette's published program, "SpeedScript 3.0: All Machine Language
//! Word Processor for Commodore 64" (COMPUTE!, March 1985; the assembly listing is also in COMPUTE!'s book of the
//! same year), as its source and article say it, read as a description of the bytes and not copied:
//! - The text is kept as the C64's screen codes, not PETSCII (the program's own routine converts them to Commodore
//!   ASCII for printing): 1 to 26 are the letters a to z, 65 to 90 the capitals, 32 to 63 as ASCII, 0 is `@`.
//! - The return mark that ends a paragraph is screen code 31 (RETCHAR in the listing), a left-pointing arrow.
//! - Format commands are typed after CTRL-V (CTRL-3 in the Gazette's earlier version) and are stored in reverse video,
//!   that is as the screen code plus 128. Stage 1 commands, a letter and often a number, are `W A L R T B S N H F @ P
//!   ? X M I G J`, on a line of their own ended by a return mark. Header and footer text (H, F) is the rest of that
//!   line. Stage 2 commands are inside a line: `C` centre, `E` edge right, `#` the page number, `U` underline on and off.
//! - A document is saved as a PRG file, the two bytes of its load address first, then the text. The format has been
//!   the same through versions 1.0, 2.0 and 3.x, and the Atari and Apple ports use their own screen codes, so only the
//!   C64 and VIC-20 files are read here.
//!
//! The settings a document is printed with (margins, page length) are held by the commands in the text, which the
//! model here has no place for; they're listed in the notes with where they are.

use super::{Align, Block, Builder, Confidence, Doc};
use crate::i18n::{tf, tr};

const RETURN_MARK: u8 = 31;

/// The stage 1 commands, from the program's table.
const STAGE_ONE: &[u8] = b"walrtbsnhf@p?xmigj";

/// A screen code as the character it stands for in the upper and lower case set, if it's one.
fn screen_char(c: u8) -> Option<char> {
    Some(match c {
        0 => '@',
        1..=26 => char::from(b'a' + c - 1),
        27 => '[',
        28 => '\u{A3}',
        29 => ']',
        30 => '\u{2191}',
        32..=63 => char::from(c),
        65..=90 => char::from(b'A' + c - 65),
        _ => return None,
    })
}

/// The command letter a reverse-video byte stands for.
fn command_letter(c: u8) -> Option<u8> {
    screen_char(c & 0x7F).filter(char::is_ascii).map(|ch| ch.to_ascii_lowercase() as u8)
}

/// How much of a file's bytes are the text, past a load address if it has one: its start and why.
fn text_start(name: &str, bytes: &[u8]) -> Option<(usize, String)> {
    let sequential = name.ends_with(".seq") || name.ends_with(".txt");
    if bytes.len() >= 4 && !sequential {
        let address = u16::from_le_bytes([bytes[0], bytes[1]]);
        // The text area is in RAM above BASIC, never in the zero page or the stacks.
        if address >= 0x0400 && fits(&bytes[2..]).is_some() {
            return Some((2, tf!("a PRG file loading at ${:04X}", address)));
        }
    }
    fits(bytes).map(|_| (0, tr("no load address in front").into()))
}

/// Whether the bytes are SpeedScript's text: how many return marks, and how much of it is lower case letters.
fn fits(text: &[u8]) -> Option<usize> {
    if text.len() < 24 || text.len() > super::MOST_OPENED_BYTES {
        return None;
    }
    let returns = text.iter().filter(|c| **c == RETURN_MARK).count();
    let letters = text.iter().filter(|c| matches!(**c, 1..=26)).count();
    let spaces = text.iter().filter(|c| **c == 32).count();
    let capitals = text.iter().filter(|c| matches!(**c, 65..=90)).count();
    let stray = text.iter().filter(|c| matches!(**c, 91..=127)).count();
    let zeros = text.iter().filter(|c| **c == 0).count();
    // Reverse video is for format commands only: a letter or a digit, or a return mark's own.
    let reverse = text.iter().filter(|c| **c >= 128).count();
    let wrong_reverse = text.iter().filter(|c| **c >= 128 && command_letter(**c).is_none() && !matches!(**c & 0x7F, 31..=63)).count();
    let n = text.len();
    if returns == 0 || stray * 50 > n || zeros * 50 > n || wrong_reverse > 0 || reverse * 4 > n {
        return None;
    }
    // Words: lower case letters make up most of the characters, and the spaces come between them.
    if (letters + capitals) * 2 < n || spaces * 12 < n || letters < capitals {
        return None;
    }
    Some(returns)
}

pub fn probe(name: &str, bytes: &[u8]) -> Option<(Confidence, String)> {
    let (start, how) = text_start(name, bytes)?;
    let text = &bytes[start..];
    let returns = fits(text)?;
    // A format command's own signature: a reverse stage 1 letter then digits or a return mark.
    let commands = text.windows(2).filter(|w| w[0] >= 128 && command_letter(w[0]).is_some_and(|l| STAGE_ONE.contains(&l)) && (matches!(w[1] & 0x7F, 48..=57) || w[1] == RETURN_MARK)).count();
    let why = tf!("{} return mark(s) (screen code 31) in screen-code text, {}", returns, how);
    if commands > 0 {
        return Some((Confidence::High, tf!("{}; {} format command(s) in reverse video", why, commands)));
    }
    Some((Confidence::Medium, why))
}

pub fn read(bytes: &[u8]) -> Doc {
    let start = text_start("", bytes).map_or(0, |(start, _)| start);
    let text = &bytes[start..];
    let mut doc = Doc { format: "SpeedScript".into(), ..Doc::default() };
    let mut b = Builder { width: 1, ..Builder::default() };
    let mut centred_line = false;
    let mut dropped: Vec<(String, usize, usize)> = Vec::new();
    let mut unknown: Vec<usize> = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let c = text[i];
        let at = start + i;
        b.at = Some(at);
        i += 1;
        if c == RETURN_MARK {
            if centred_line {
                b.align = Align::Centre;
                centred_line = false;
            }
            b.end_paragraph();
            continue;
        }
        if c >= 128 {
            let letter = command_letter(c);
            let Some(letter) = letter else {
                unknown.push(at);
                continue;
            };
            if STAGE_ONE.contains(&letter) {
                // The rest of the line is its parameter: a number, or the text of a header, footer or note.
                let end = text[i..].iter().position(|x| *x == RETURN_MARK).map_or(text.len(), |n| i + n);
                let param: String = text[i..end].iter().filter_map(|x| screen_char(x & 0x7F)).collect();
                let block = b.blocks_so_far();
                match letter {
                    b'h' => b.block(Block::Header(param.trim().to_string())),
                    b'f' => b.block(Block::Footer(param.trim().to_string())),
                    b'n' => b.block(Block::PageBreak),
                    b'i' | b'g' => dropped.push((tr("information notes and links to other files").into(), at, block)),
                    _ => dropped.push((tr("margins, page length and printing settings").into(), at, block)),
                }
                i = (end + 1).min(text.len());
                continue;
            }
            match letter {
                b'c' => centred_line = true,
                b'u' => b.style.underline = !b.style.underline,
                b'e' => dropped.push((tr("right-edge alignment").into(), at, b.blocks_so_far())),
                b'#' => b.push('#'),
                _ => unknown.push(at),
            }
            continue;
        }
        match screen_char(c) {
            Some(ch) => b.push(ch),
            None => {
                unknown.push(at);
                b.push('\u{FFFD}');
            }
        }
    }
    if let Some(first) = unknown.first() {
        let places: Vec<String> = unknown.iter().take(8).map(|at| format!("0x{at:X}")).collect();
        doc.problem(*first, 0, tf!("{} code(s) SpeedScript's text doesn't use, at {}", unknown.len(), places.join(", ")), false);
    }
    let mut seen: Vec<String> = Vec::new();
    for (what, at, block) in dropped {
        if !seen.contains(&what) {
            doc.problem(at, block, tf!("SpeedScript's {} aren't carried over (the first is here).", what), false);
            seen.push(what);
        }
    }
    doc.blocks = b.finish();
    doc.problems.sort_by_key(|p| p.at);
    doc
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::legacy_docs::{Target, to_text};

    /// Text as SpeedScript keeps it: screen codes, return marks, format commands in reverse video.
    fn screen(text: &str) -> Vec<u8> {
        text.chars()
            .map(|c| match c {
                '\n' => RETURN_MARK,
                'a'..='z' => c as u8 - b'a' + 1,
                'A'..='Z' => c as u8 - b'A' + 65,
                // A reverse-video format letter, written as `^x`'s second character.
                c => c as u8,
            })
            .collect()
    }

    /// A document with a header, a margin command, a centred line and underlined words, as a PRG file.
    pub fn sample() -> Vec<u8> {
        let mut text = Vec::new();
        text.push(command_byte(b'h'));
        text.extend(screen("Letter to Dad\n"));
        text.push(command_byte(b'l'));
        text.extend(screen("10\n"));
        text.push(command_byte(b'c'));
        text.extend(screen("Dear Dad\n"));
        text.extend(screen("This is the first line of a longer paragraph, as it was typed in to the word processor with "));
        text.push(command_byte(b'u'));
        text.extend(screen("under"));
        text.push(command_byte(b'u'));
        text.extend(screen("lined words.\nAnd a second paragraph follows, with plain words only in it.\n"));
        let mut file = vec![0x00, 0x5E];
        file.extend(text);
        file
    }

    fn command_byte(letter: u8) -> u8 {
        (letter - b'a' + 1) | 0x80
    }

    #[test]
    fn speedscript_text_commands_and_wrapper() {
        let bytes = sample();
        let (confidence, why) = probe("LETTER", &bytes).unwrap();
        assert_eq!(confidence, Confidence::High, "{why}");
        assert!(why.contains("$5E00") && why.contains("format command"), "{why}");
        let doc = read(&bytes);
        assert_eq!(doc.blocks[0], Block::Header("Letter to Dad".into()));
        let text = to_text(&doc);
        assert!(text.starts_with("Dear Dad\nThis is the first line"), "{text}");
        assert!(text.contains("underlined words."));
        assert!(matches!(&doc.blocks[1], Block::Paragraph { align: Align::Centre, .. }));
        assert!(Target::Rtf.write(&doc).contains("{\\ul under}"));
        assert!(doc.notes.iter().any(|n| n.contains("margins, page length") && n.contains("At byte 0x")), "{:?}", doc.notes);
    }

    #[test]
    fn runs_know_their_bytes() {
        let bytes = sample();
        let doc = read(&bytes);
        let found = doc.blocks.iter().find_map(|b| match b {
            Block::Paragraph { runs, .. } => runs.iter().find(|r| r.style.underline),
            _ => None,
        });
        let (a, z) = found.unwrap().src.unwrap();
        assert_eq!(&bytes[a..z], &screen("under")[..]);
    }

    #[test]
    fn without_format_commands_it_is_medium_and_a_bare_file_is_read_too() {
        let plain = screen("This is a first paragraph written in the word processor, long enough to be sure.\nAnd then a second one, again in plain words with nothing else.\n");
        let (confidence, _) = probe("x.seq", &plain).unwrap();
        assert_eq!(confidence, Confidence::Medium);
        assert_eq!(to_text(&read(&plain)).lines().count(), 2);
    }

    #[test]
    fn other_files_are_not_taken_for_speedscript() {
        assert_eq!(probe("a.txt", b"Plain ASCII text, with lower case letters and a line.\r\nAnother line of it here.\r\n"), None);
        assert_eq!(probe("a", &[0u8; 100]), None);
        // A C64 BASIC program: load address, link, line number, tokens.
        let basic = [0x01, 0x08, 0x0C, 0x08, 0x0A, 0x00, 0x99, 0x22, 0x48, 0x49, 0x22, 0x00, 0x00, 0x00, 0x1F, 0x1F, 0x1F, 0x1F, 0x1F, 0x1F, 0x1F, 0x1F, 0x1F, 0x1F, 0x1F, 0x1F, 0x1F, 0x1F];
        assert_eq!(probe("HELLO", &basic), None);
        // A Spectrum BASIC program, as a file.
        assert_eq!(probe("a", &[0x00, 0x0A, 0x0C, 0x00, 0xF5, 0x22, 0x48, 0x49, 0x22, 0x0D, 0x00, 0x14, 0x05, 0x00, 0xEC, 0x31, 0x0E, 0, 0, 1, 0, 0, 0x0D, 0x80]), None);
    }

    #[test]
    fn odd_codes_are_listed_with_their_places() {
        let mut bytes = screen("A paragraph of plain text that is long enough to pass for a document here.\n");
        bytes.insert(5, 100);
        let doc = read(&bytes);
        assert!(doc.notes.iter().any(|n| n.contains("At byte 0x5")), "{:?}", doc.notes);
    }
}
