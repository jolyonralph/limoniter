//! LocoScript documents, from the Amstrad PCW (Locomotive Software's word processor, which came with the machine).
//!
//! What each version rests on, and how far:
//! - **LocoScript 1** (file version bytes `01 01`): John Elliott's page "LocoScript 1 file format" at
//!   seasip.info/Unix/Joyce/ls1frm.html ("my best guess ... based on examining a variety of documents"): the 128-byte
//!   header starting `JOY`, whose last byte (&7F) is the sum of the 127 before it (the Archive Team's LocoScript page
//!   says so, and every sample agrees); the chunks of 128-byte records from the record the header names, each with a
//!   13-byte head and then text and markup ended by &80; the markup codes &81 to &8B; the PCW character set. Checked
//!   against the three real LocoScript 1 files in the public sample set at sembiance.com/fileFormatSamples/document/
//!   locoScriptDocument (two templates and a CP/M menu text, all cut short at 2047 bytes, with a sum that matches): the
//!   text reads (German, with the PCW's a-umlaut at &F0, o-umlaut at &F3, u-umlaut at &F4) and the codes' lengths
//!   keep the reading in step to the end of each. Where Elliott's page is unclear (the "justified" form of &89, which
//!   is probably &8B) the reader follows the page and says so.
//! - **LocoScript 2, 3 and 4** (`01 02`, `01 04` for 3 and 2.5x, `01 06`): no description of their layout is
//!   published (the Archive Team page says so, and that Locomotive's own is under NDA). What is known and used here:
//!   the same `JOY` header with the same checksum, and the version bytes (from the Archive Team page and PRONOM). The
//!   body was compared with two real LocoScript 2 files (the same sample set, `08-DOCUMENT.000` and `09-DRAFTCER.A00`,
//!   one document cut short): the text in them is in plain ASCII with &01 for a space, &08 and a byte for the end of a
//!   line (1 soft, 2 hard) and &06 and two bytes for a start of line, in blocks after tables of layouts. So for these
//!   versions the reader only recovers text: runs of words with &01 between them are taken as text and everything
//!   else is skipped. Accents, styles, layouts and headers are not recovered, and nothing was seen of LocoScript 3
//!   or 4 bodies at all, so for them the text recovery is a hope and not a fact; both are said so in the notes.
//!
//! The PCW's character set is the CP/M Plus one (Wikipedia, "Amstrad CP/M Plus character set") from &A0, with the
//! symbols in &00 to &1F; the box-drawing characters at &80 to &9F are LocoScript's codes instead (Archive Team).

use super::{Block, Builder, Confidence, Doc};
use crate::i18n::{tf, tr};

/// The most chunks read from one file, as a defence against a header that lies.
const MOST_CHUNKS: usize = 20_000;

/// Which LocoScript a file is from, by its two version bytes.
fn version_name(version: [u8; 2]) -> Option<&'static str> {
    match version {
        [1, 1] => Some("LocoScript 1"),
        [1, 2] => Some("LocoScript 2"),
        [1, 4] => Some("LocoScript 3"),
        [1, 6] => Some("LocoScript 4"),
        // What LocoScript 4 calls the export forms of the earlier versions.
        [1, 0] => Some("LocoScript 2 (export)"),
        [1, 3] => Some("LocoScript 3 (export)"),
        [1, 5] => Some("LocoScript 4 (export)"),
        _ => None,
    }
}

fn checksum_matches(bytes: &[u8]) -> bool {
    bytes.get(..128).is_some_and(|head| head[..127].iter().fold(0u8, |sum, b| sum.wrapping_add(*b)) == head[127])
}

/// The first number of the version: 1 for LocoScript 1, 2 and up for the others.
fn is_version_one(bytes: &[u8]) -> bool {
    bytes.get(3..5) == Some(&[1, 1])
}

pub fn probe(bytes: &[u8]) -> Option<(Confidence, String)> {
    if bytes.len() < 128 || &bytes[..3] != b"JOY" {
        return None;
    }
    let name = version_name([bytes[3], bytes[4]])?;
    let sum = checksum_matches(bytes);
    let how = if is_version_one(bytes) { tr("its text and codes are read") } else { tr("only its text is recovered; the layout of this version isn't published") };
    if sum {
        Some((Confidence::High, tf!("starts JOY, version bytes for {}, and the sum of the header's 127 bytes matches its last ({})", name, how)))
    } else {
        Some((Confidence::Medium, tf!("starts JOY, version bytes for {}, but the header's sum doesn't match ({})", name, how)))
    }
}

/// The PCW's character at a code, if it is one.
fn pcw_char(c: u8) -> Option<char> {
    const LOW: &str = "\u{221E}\u{2299}\u{393}\u{394}\u{2297}\u{D7}\u{F7}\u{2234}\u{3A0}\u{2193}\u{3A3}\u{2190}\u{2192}\u{B1}\u{2194}\u{3A9}\u{3B1}\u{3B2}\u{3B3}\u{3B4}\u{3B5}\u{3B8}\u{3BB}\u{3BC}\u{3C0}\u{3C1}\u{3C3}\u{3C4}\u{3C6}\u{3C7}\u{3C8}\u{3C9}";
    const HIGH: &str = "\u{AA}\u{BA}\u{B0}\u{A3}\u{A9}\u{B6}\u{A7}\u{2020}\u{BC}\u{BD}\u{BE}\u{AB}\u{BB}\u{20A7}\u{BF}\u{A1}\u{192}\u{A2}\u{A8}\u{B4}\u{2C6}\u{2030}\u{215B}\u{215C}\u{215D}\u{215E}\u{DF}\u{25CB}\u{2022}\u{A5}\u{AE}\u{2122}\u{C1}\u{C9}\u{CD}\u{D3}\u{DA}\u{C2}\u{CA}\u{CE}\u{D4}\u{DB}\u{C0}\u{C8}\u{CC}\u{D2}\u{D9}\u{178}\u{C4}\u{CB}\u{CF}\u{D6}\u{DC}\u{C7}\u{C6}\u{C5}\u{D8}\u{D1}\u{C3}\u{D5}\u{2265}\u{2264}\u{2260}\u{2243}\u{E1}\u{E9}\u{ED}\u{F3}\u{FA}\u{E2}\u{EA}\u{EE}\u{F4}\u{FB}\u{E0}\u{E8}\u{EC}\u{F2}\u{F9}\u{FF}\u{E4}\u{EB}\u{EF}\u{F6}\u{FC}\u{E7}\u{E6}\u{E5}\u{F8}\u{F1}\u{E3}\u{F5}\u{21D2}\u{21D0}\u{21D4}\u{2261}";
    match c {
        0x00..=0x1F => LOW.chars().nth(usize::from(c)),
        // The slashed zero or the plain one: both are a zero here.
        0x30 | 0x7F => Some('0'),
        0x5E => Some('^'),
        0x20..=0x7E => Some(char::from(c)),
        0xA0..=0xFF => HIGH.chars().nth(usize::from(c - 0xA0)),
        _ => None,
    }
}

pub fn read(bytes: &[u8]) -> Doc {
    if bytes.len() < 128 || &bytes[..3] != b"JOY" {
        let mut doc = Doc { format: "LocoScript".into(), ..Doc::default() };
        doc.problem(0, 0, tr("This isn't a LocoScript document: it doesn't start with JOY.").into(), true);
        return doc;
    }
    let name = version_name([bytes[3], bytes[4]]).unwrap_or("LocoScript");
    if is_version_one(bytes) { read_one(bytes) } else { read_later(bytes, name) }
}

/// LocoScript 1, from Elliott's description.
fn read_one(bytes: &[u8]) -> Doc {
    let mut doc = Doc { format: "LocoScript 1".into(), ..Doc::default() };
    if !checksum_matches(bytes) {
        doc.problem(0x7F, 0, tr("The header's checksum byte doesn't match its other bytes; the file may be damaged.").into(), false);
    }
    let mut b = Builder { width: 1, ..Builder::default() };
    let mut at = usize::from(bytes[0x7E]) * 128;
    if at < 128 {
        doc.problem(0x7E, 0, tr("The header says the text starts inside the header; it was read from the first record after it.").into(), false);
        at = 128;
    }
    let mut counts = Counts::default();
    let mut first_page_chunk = true;
    for _ in 0..MOST_CHUNKS {
        let Some(head) = bytes.get(at..at + 13) else { break };
        let records = usize::from(head[0]);
        // A chunk of no records, or of the CP/M's fill byte, is the end of what's in use.
        if records == 0 || head[0] == 0xE5 {
            break;
        }
        if head[2] & 0x80 != 0 {
            if !first_page_chunk {
                b.block(Block::PageBreak);
            }
            first_page_chunk = false;
        }
        let end = (at + records * 128).min(bytes.len());
        read_chunk(bytes, at + 13, end, &mut b, &mut doc, &mut counts);
        if at + records * 128 > bytes.len() {
            doc.problem(bytes.len().saturating_sub(1), b.blocks_so_far(), tr("The file ends inside a chunk of text; what came before is shown.").into(), true);
            break;
        }
        at += records * 128;
    }
    counts.report(&mut doc);
    doc.notes.push(tr("Layouts (margins, tab stops, pitch), the header and footer settings and page numbering are kept in LocoScript's tables and are not carried over.").into());
    doc.blocks = b.finish();
    doc.problems.sort_by_key(|p| p.at);
    doc
}

/// What was met and not carried over, with where it was first met.
#[derive(Default)]
struct Counts {
    unknown: Vec<(usize, u8)>,
    layout: Option<(usize, usize)>,
    styles: Option<(usize, usize, &'static str)>,
    codes: Option<(usize, usize)>,
}

impl Counts {
    fn report(&self, doc: &mut Doc) {
        if let Some((at, block)) = self.layout {
            doc.problem(at, block, tr("Layout, pitch, line spacing and keep-together codes in the text are not carried over (the first is here).").into(), false);
        }
        if let Some((at, block, what)) = self.styles {
            doc.problem(at, block, tf!("The text style {} has no equivalent here and is left out (the first is here).", what), false);
        }
        if let Some((at, block)) = self.codes {
            doc.problem(at, block, tr("Mail-merge and spelling marks are left out (the first is here).").into(), false);
        }
        if let Some((first, _)) = self.unknown.first() {
            let mut codes: Vec<String> = self.unknown.iter().map(|(_, c)| format!("&{c:02X}")).collect();
            codes.sort();
            codes.dedup();
            doc.problem(*first, 0, tf!("{} code(s) in the text that Elliott's description doesn't give, skipped: {}.", self.unknown.len(), codes.into_iter().take(8).collect::<Vec<_>>().join(" ")), false);
        }
    }
}

fn read_chunk(bytes: &[u8], from: usize, end: usize, b: &mut Builder, doc: &mut Doc, counts: &mut Counts) {
    let _ = doc;
    let mut i = from;
    let take = |i: usize, n: usize| -> Option<&[u8]> { bytes.get(i..i + n).filter(|_| i + n <= end) };
    // A soft end of line: the words either side stay apart, unless a hyphen joins them.
    let soft_end = |b: &mut Builder| {
        let text = b.current();
        if text.chars().last().is_some_and(|c| !c.is_whitespace() && c != '-') {
            b.push(' ');
        }
    };
    while i < end {
        let c = bytes[i];
        b.at = Some(i);
        match c {
            0x80 => return,
            0x81 => {
                b.push(' ');
                i += 1;
            }
            0x82 => {
                let Some(code) = take(i, 2) else { return };
                match code[1] {
                    0 | 1 => b.block(Block::PageBreak),
                    2 => b.push('-'),
                    3 => b.push(' '),
                    4 | 5 => b.push('#'),
                    _ => {}
                }
                i += 2;
            }
            0x83 | 0x84 => {
                let Some(code) = take(i, 2) else { return };
                let on = c == 0x83;
                match code[1] {
                    0 => b.style.bold = on,
                    1 | 2 => b.style.underline = on,
                    5 => b.style.italic = on,
                    6 => {
                        b.style.superscript = on;
                        b.style.subscript &= !on;
                    }
                    7 => {
                        b.style.subscript = on;
                        b.style.superscript &= !on;
                    }
                    3 => counts.styles = counts.styles.or(Some((i, b.blocks_so_far(), "reverse video"))),
                    4 => counts.styles = counts.styles.or(Some((i, b.blocks_so_far(), "double strike"))),
                    _ => counts.codes = counts.codes.or(Some((i, b.blocks_so_far()))),
                }
                i += 2;
            }
            0x85 => {
                let Some(code) = take(i, 3) else { return };
                if code[1] != 0 {
                    counts.layout = counts.layout.or(Some((i, b.blocks_so_far())));
                } else if code[2] != 0 {
                    soft_end(b);
                }
                i += 3;
            }
            0x86 => {
                // The start of a line, and where its right-hand end is.
                if take(i, 3).is_none() {
                    return;
                }
                i += 3;
            }
            0x88 => {
                let Some(code) = take(i, 2) else { return };
                match code[1] {
                    1 => soft_end(b),
                    2 => b.end_paragraph(),
                    4..=7 => b.push('\t'),
                    _ => {}
                }
                i += 2;
            }
            0x89 => {
                let Some(code) = take(i, 5) else { return };
                // Tab, indent tab, centre and right align move the text along.
                if matches!(code[1], 4..=7) {
                    b.push('\t');
                }
                i += 5;
            }
            0x8A => {
                let Some(code) = take(i, 6) else { return };
                if code[1] == 1 {
                    soft_end(b);
                }
                i += 6;
            }
            0x8B => {
                // Elliott's page gives the justified form of &89 as five bytes and three more.
                let Some(code) = take(i, 8) else { return };
                if matches!(code[1], 4..=7) {
                    b.push('\t');
                }
                i += 8;
            }
            0x87 | 0x8C..=0x9F => {
                counts.unknown.push((i, c));
                i += 1;
            }
            _ => {
                match pcw_char(c) {
                    Some(ch) => b.push(if c == 0x20 { '\u{A0}' } else { ch }),
                    None => counts.unknown.push((i, c)),
                }
                i += 1;
            }
        }
    }
}

/// LocoScript 2, 3 and 4: text only, found by its pattern.
fn read_later(bytes: &[u8], name: &str) -> Doc {
    let mut doc = Doc { format: name.into(), ..Doc::default() };
    if !checksum_matches(bytes) {
        doc.problem(0x7F, 0, tr("The header's checksum byte doesn't match its other bytes; the file may be damaged.").into(), false);
    }
    let mut b = Builder { width: 1, ..Builder::default() };
    let mut i = 128;
    let mut runs = 0usize;
    let mut first_run: Option<usize> = None;
    while i < bytes.len() {
        match text_run(bytes, i) {
            Some(end) => {
                first_run.get_or_insert(i);
                runs += 1;
                // A paragraph that goes on from the last run is joined to it by a space.
                emit_run(bytes, i, end, &mut b);
                i = end;
            }
            None => i += 1,
        }
    }
    doc.blocks = b.finish();
    if let Some(at) = first_run {
        doc.problem(at, 0, tf!("The text of {} was recovered by its pattern ({} stretches of words, from the first here), not read through the file's structure, which isn't published. Accents, styles, layouts, headers, footers and page breaks are not recovered, and some text may be missing.", name, runs), false);
    } else {
        doc.problem(128, 0, tf!("No text was found in this {} file by its pattern; the layout of this version isn't published, so nothing else can be read.", name), true);
    }
    doc
}

/// Where a stretch of text that starts at `from` ends, if it is one. In the real LocoScript 2 files seen, words are
/// plain ASCII with &01 between them, and a line ends &08 then 1 (soft) or 2 (hard), and starts &06 and two bytes.
/// Tables of binary data hold few such patterns, so a stretch has to have at least six words to count, and no more
/// line ends than words.
fn text_run(bytes: &[u8], from: usize) -> Option<usize> {
    let word_byte = |c: u8| (0x21..=0x7E).contains(&c);
    if !word_byte(bytes[from]) || (from > 0 && word_byte(bytes[from - 1])) {
        return None;
    }
    let mut i = from;
    let mut words = 0usize;
    let mut ends = 0usize;
    let mut in_word = false;
    while i < bytes.len() {
        let c = bytes[i];
        if word_byte(c) {
            if !in_word {
                words += 1;
                in_word = true;
            }
            i += 1;
        } else if c == 0x01 {
            in_word = false;
            i += 1;
        } else if c == 0x08 && bytes.get(i + 1).is_some_and(|n| matches!(n, 1 | 2)) {
            in_word = false;
            ends += 1;
            i += 2;
            // A line ends and the next starts: &06 and two bytes, or another line end.
            if bytes.get(i) == Some(&0x06) && i + 3 <= bytes.len() {
                i += 3;
            }
        } else {
            break;
        }
    }
    // Page-layout tables hold runs of line ends with hardly a word between them; text has several words to a line.
    (words >= 6 && ends <= words).then_some(i)
}

fn emit_run(bytes: &[u8], from: usize, end: usize, b: &mut Builder) {
    let mut i = from;
    while i < end {
        b.at = Some(i);
        match bytes[i] {
            0x01 => {
                b.push(' ');
                i += 1;
            }
            0x08 => {
                if bytes.get(i + 1) == Some(&2) {
                    b.end_paragraph();
                } else if b.current().chars().last().is_some_and(|c| !c.is_whitespace()) {
                    b.push(' ');
                }
                i += 2;
                if bytes.get(i) == Some(&0x06) {
                    i += 3;
                }
            }
            c => {
                b.push(char::from(c));
                i += 1;
            }
        }
    }
    b.end_paragraph();
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::legacy_docs::{Align, Target, to_text};

    /// A 128-byte header as Elliott gives it, for a version, naming the record the first chunk is in.
    fn header(version: [u8; 2], first_record: u8) -> Vec<u8> {
        let mut head = vec![0u8; 128];
        head[..3].copy_from_slice(b"JOY");
        head[3..5].copy_from_slice(&version);
        for (i, c) in b"A test document".iter().enumerate() {
            head[5 + i] = *c;
        }
        head[0x5F] = 5;
        head[0x60] = 10;
        head[0x61] = b'.';
        head[0x62] = 0x7F;
        head[0x7E] = first_record;
        head[0x7F] = head[..127].iter().fold(0u8, |s, b| s.wrapping_add(*b));
        head
    }

    /// A chunk with the given flags and body, padded with zeros to whole records.
    fn chunk(flags: u8, body: &[u8]) -> Vec<u8> {
        let mut out = vec![0u8; 13];
        out[2] = flags;
        out.extend_from_slice(body);
        out.push(0x80);
        let records = out.len().div_ceil(128);
        out.resize(records * 128, 0);
        out[0] = records as u8;
        out
    }

    /// Text in the PCW's set for the tests: spaces become &81, as LocoScript keeps them.
    fn words(text: &str) -> Vec<u8> {
        text.chars()
            .map(|c| match c {
                ' ' => 0x81,
                '\u{E4}' => 0xF0,
                '\u{F6}' => 0xF3,
                '\u{FC}' => 0xF4,
                '\u{DF}' => 0xBA,
                '\u{A3}' => 0xA3,
                c => c as u8,
            })
            .collect()
    }

    /// A LocoScript 1 document: layouts in the record after the header (left empty), then two pages of text.
    pub fn sample() -> Vec<u8> {
        let mut file = header([1, 1], 2);
        file.extend(vec![0u8; 128]);
        let mut first = vec![0x89, 0x00, 0x0A, 0xC8, 0x00, 0x88, 0x08, 0x86, 0xDC, 0x05];
        // Bold heading, a hard end of line, then a paragraph in two lines with italic and umlauts, a tab and the pound.
        first.extend([0x83, 0x00]);
        first.extend(words("Heading"));
        first.extend([0x84, 0x00, 0x88, 0x02, 0x86, 0xDC, 0x05]);
        first.extend(words("Gr\u{FC}\u{DF}e from the m\u{F6}ther of "));
        first.extend([0x83, 0x05]);
        first.extend(words("three"));
        first.extend([0x84, 0x05]);
        first.extend(words(" children, costing"));
        // A soft end of line then the next line starts; a tab (a change of position caused by a tab); the pound.
        first.extend([0x88, 0x01, 0x86, 0x00, 0x00]);
        first.extend([0x89, 0x04, 0x0F, 0x2C, 0x01]);
        first.extend(words("\u{A3}5 and \u{E4}"));
        first.extend([0x88, 0x02, 0x86, 0xDC, 0x05]);
        file.extend(chunk(0x81, &first));
        let mut second = vec![0x89, 0x00, 0x0A, 0xC8, 0x00];
        second.extend(words("Page two."));
        second.extend([0x88, 0x02]);
        file.extend(chunk(0x81, &second));
        file
    }

    #[test]
    fn locoscript_one_text_styles_tabs_pages_and_notes() {
        let bytes = sample();
        let (confidence, why) = probe(&bytes).unwrap();
        assert_eq!(confidence, Confidence::High, "{why}");
        assert!(why.contains("LocoScript 1") && why.contains("sum"), "{why}");
        let doc = read(&bytes);
        let text = to_text(&doc);
        assert!(text.contains("Heading\n"), "{text}");
        assert!(text.contains("Gr\u{FC}\u{DF}e from the m\u{F6}ther of three children, costing \t\u{A3}5 and \u{E4}"), "{text}");
        assert!(text.contains("\u{E4}"), "{text}");
        assert!(doc.blocks.contains(&Block::PageBreak));
        assert!(text.contains("Page two."));
        let rtf = Target::Rtf.write(&doc);
        assert!(rtf.contains("{\\b Heading}") && rtf.contains("{\\i three}"), "{rtf}");
        assert!(doc.notes.iter().any(|n| n.contains("Layouts")));
        assert!(matches!(&doc.blocks[0], Block::Paragraph { align: Align::Left, .. }));
    }

    #[test]
    fn runs_know_their_bytes() {
        let bytes = sample();
        let doc = read(&bytes);
        let found = doc.blocks.iter().find_map(|b| match b {
            Block::Paragraph { runs, .. } => runs.iter().find(|r| r.style.italic),
            _ => None,
        });
        let (a, z) = found.unwrap().src.unwrap();
        assert_eq!(&bytes[a..z], b"three");
    }

    #[test]
    fn a_wrong_checksum_is_medium_and_noted() {
        let mut bytes = sample();
        bytes[0x7F] ^= 0x55;
        let (confidence, _) = probe(&bytes).unwrap();
        assert_eq!(confidence, Confidence::Medium);
        let doc = read(&bytes);
        assert!(doc.notes.iter().any(|n| n.contains("checksum") && n.contains("0x7F")), "{:?}", doc.notes);
        assert!(to_text(&doc).contains("Heading"));
    }

    #[test]
    fn each_version_is_named_apart() {
        for (version, name) in [([1, 1], "LocoScript 1"), ([1, 2], "LocoScript 2"), ([1, 4], "LocoScript 3"), ([1, 6], "LocoScript 4")] {
            let mut bytes = header(version, 2);
            bytes.extend(vec![0u8; 256]);
            let (_, why) = probe(&bytes).unwrap();
            assert!(why.contains(name), "{why}");
        }
        let mut odd = header([1, 9], 2);
        odd.extend(vec![0u8; 128]);
        assert_eq!(probe(&odd), None);
    }

    /// The pattern of the real LocoScript 2 files: words of ASCII with &01 between, lines ending &08 and 1 or 2.
    pub fn later_sample(version: [u8; 2]) -> Vec<u8> {
        let mut file = header(version, 1);
        // A table of binary data first, as the real ones have (it must not be taken for text).
        file.extend([0x16, 0x4C, 0xEF, 0x24, 0xD0, 0xA6, 0x49, 0x94, 0x7A, 0x0D, 0xB6, 0x7B, 0x14, 0x14, 0x78, 0x02]);
        file.extend(vec![0u8; 40]);
        for (i, line) in ["KENT WAS PREPARED AND A SUBSEQUENT ENQUIRY TOOK PLACE", "VARIOUS RECOMMENDATIONS WERE PROPOSED BY THE OFFICER"].iter().enumerate() {
            for c in line.bytes() {
                file.push(if c == b' ' { 1 } else { c });
            }
            file.extend([0x01, 0x08, if i == 1 { 2 } else { 1 }, 0x06, 0x00, 0x00]);
        }
        file.extend([0x08, 0x02, 0x06, 0xDC, 0x05]);
        file.extend(vec![0u8; 20]);
        file
    }

    #[test]
    fn later_versions_give_their_words_and_say_how() {
        for version in [[1, 2], [1, 4], [1, 6]] {
            let bytes = later_sample(version);
            let (confidence, why) = probe(&bytes).unwrap();
            assert_eq!(confidence, Confidence::High, "{why}");
            assert!(why.contains("only its text is recovered"), "{why}");
            let doc = read(&bytes);
            let text = to_text(&doc);
            assert!(text.starts_with("KENT WAS PREPARED AND A SUBSEQUENT ENQUIRY TOOK PLACE VARIOUS RECOMMENDATIONS WERE PROPOSED BY THE OFFICER"), "{text}");
            assert!(doc.notes.iter().any(|n| n.contains("recovered by its pattern") && n.contains("At byte 0x")), "{:?}", doc.notes);
        }
    }

    #[test]
    fn a_table_of_line_ends_with_a_few_words_is_not_text() {
        let mut bytes = header([1, 2], 1);
        for page in 1..4u8 {
            for c in b"Top of " {
                bytes.push(if *c == b' ' { 1 } else { *c });
            }
            bytes.extend([b'0' + page, 0x01, b'x', 0x01, b'y', 0x01, b'z']);
            for _ in 0..30 {
                bytes.extend([0x08, 0x02, 0x06, 0xDC, 0x05]);
            }
        }
        bytes.extend(vec![0u8; 100]);
        let doc = read(&bytes);
        assert!(doc.notes.iter().any(|n| n.contains("No text was found")), "{:?}", doc.notes);
    }

    #[test]
    fn a_later_file_with_no_words_says_so() {
        let mut bytes = header([1, 2], 1);
        bytes.extend(vec![0u8; 512]);
        let doc = read(&bytes);
        assert!(doc.notes.iter().any(|n| n.contains("No text was found")), "{:?}", doc.notes);
    }

    #[test]
    fn truncated_and_random_files_never_panic() {
        for bytes in [sample(), later_sample([1, 2])] {
            for n in 0..bytes.len() {
                let _ = probe(&bytes[..n]);
                let _ = to_text(&read(&bytes[..n]));
            }
            let mut seed = 0x9E37_79B9u32;
            for _ in 0..300 {
                let mut noise = bytes.clone();
                for _ in 0..10 {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let at = (seed >> 8) as usize % noise.len();
                    noise[at] = (seed >> 24) as u8;
                }
                let _ = to_text(&read(&noise));
            }
        }
    }

    #[test]
    fn other_files_are_not_locoscript() {
        assert_eq!(probe(b"JOY is what this plain text begins with, but it is not a document."), None);
        assert_eq!(probe(&[0u8; 300]), None);
        // The PC versions start DOC and are not read here.
        let mut pc = sample();
        pc[..3].copy_from_slice(b"DOC");
        assert_eq!(probe(&pc), None);
    }

    /// Real documents, kept by hand outside the repository: set LOCOSCRIPT_SAMPLES to a folder of them to check against.
    #[test]
    #[ignore]
    fn real_locoscript_documents_from_a_folder() {
        let Ok(dir) = std::env::var("LOCOSCRIPT_SAMPLES") else { return };
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let bytes = std::fs::read(&path).unwrap();
            let Some((confidence, why)) = probe(&bytes) else { println!("{path:?}: not LocoScript"); continue };
            let doc = read(&bytes);
            println!("{path:?}: {confidence:?} {why}\n  {} blocks, notes {:?}\n  {:?}", doc.blocks.len(), doc.notes, to_text(&doc).chars().take(300).collect::<String>());
        }
    }
}
