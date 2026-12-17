//! Psion Quill documents (`_doc` files), from the Sinclair QL, and the same program's Thor, OPD and MS-DOS versions.
//!
//! What this reads rests on two things, and neither is code that's copied here:
//! - Dave Walker's notes on the Psion file formats, "TexTIDY Reference" (section 2.9, Quill document files, from the
//!   QL documentation archive at sinclairql.net/djw/docs/formats): a 20-byte header (its length, the identifier
//!   `vrm1qdf0`, then the lengths of the text area, the paragraph table, the free-space table and the layout table),
//!   the text in ASCII with control characters (&00 ends a paragraph, &09 is a tab, &0F bold, &10 underline, &11
//!   subscript, &12 superscript, &1E a soft hyphen), and the 14-byte paragraph descriptors (offset, length, margins,
//!   justification). The first two paragraphs are the header and the footer text.
//! - Ten real documents from the public sample set at sembiance.com/fileFormatSamples/document/quill (nine from the QL
//!   and one, `pcvsql.doc`, from Quill for the PC, which keeps its numbers the other way round). They all follow that
//!   layout: the lengths add up to the file's, the descriptors' offsets run on from one paragraph to the next, and the
//!   text reads. Beyond the notes, the samples show that a paragraph holding only &0C is a page break, that &13 and
//!   &0E occur in text (a colour or typeface change, not described anywhere I found, so noted and not carried over),
//!   and that "nnn" in a header or footer is where the page number goes.
//! - The QL's character set (Wikipedia, "Sinclair QL character set"): the pound sign at &60, the copyright sign at &7F,
//!   and from &80 accented letters and a few symbols. The samples' &80 (a-umlaut) and &87 (u-umlaut) read as German.
//!
//! The paragraph's justification byte is 0 for left, 1 for centre and 2 for what Quill's manual calls right
//! justification, which is the text aligned on both margins (Quill's default); the page here shows 2 as left and says
//! so in a note, as the model has no justified text. Quill for MS-DOS has the same text and a different layout table
//! (header and footer flags two bytes further on), and is read the same way; only one sample of it was seen.

use super::{Align, Block, Builder, Confidence, Doc};
use crate::i18n::{tf, tr};

const SIGNATURE: &[u8; 8] = b"vrm1qdf0";
const HEADER: usize = 20;

/// The QL's character set above &7F, from &80.
const HIGH: &str = "\u{E4}\u{E3}\u{E5}\u{E9}\u{F6}\u{F5}\u{F8}\u{FC}\u{E7}\u{F1}\u{E6}\u{153}\u{E1}\u{E0}\u{E2}\u{EB}\u{E8}\u{EA}\u{EF}\u{ED}\u{EC}\u{EE}\u{F3}\u{F2}\u{F4}\u{FA}\u{F9}\u{FB}\u{DF}\u{A2}\u{A5}`\u{C4}\u{C3}\u{C5}\u{C9}\u{D6}\u{D5}\u{D8}\u{DC}\u{C7}\u{D1}\u{C6}\u{152}\u{3B1}\u{3B4}\u{3B8}\u{3BB}\u{3BC}\u{3C0}\u{3D5}\u{A1}\u{BF}\u{FFFD}\u{A7}\u{A4}\u{AB}\u{BB}\u{B0}\u{F7}\u{2190}\u{2192}\u{2191}\u{2193}";

/// A character of the QL's set as Unicode, if the QL has one there.
fn qdos_char(c: u8) -> Option<char> {
    match c {
        0x20..=0x5F | 0x61..=0x7E => Some(char::from(c)),
        0x60 => Some('\u{A3}'),
        0x7F => Some('\u{A9}'),
        0x80..=0xBF => HIGH.chars().nth(usize::from(c - 0x80)).filter(|ch| *ch != '\u{FFFD}'),
        _ => None,
    }
}

/// Where the document's parts are in the bytes, with the byte order it's kept in.
struct Layout {
    /// Where the document starts (a QDOS file header in front of it is allowed for).
    base: usize,
    big: bool,
    text: std::ops::Range<usize>,
    paragraphs: std::ops::Range<usize>,
    layout: std::ops::Range<usize>,
    /// Whether the four lengths fit in the file as the notes say they do.
    fits: bool,
}

fn number(bytes: &[u8], at: usize, size: usize, big: bool) -> Option<usize> {
    let part = bytes.get(at..at + size)?;
    let mut value = 0usize;
    for i in 0..size {
        let byte = if big { part[i] } else { part[size - 1 - i] };
        value = (value << 8) | usize::from(byte);
    }
    Some(value)
}

fn find(bytes: &[u8]) -> Option<Layout> {
    for base in [0, 64] {
        let Some(head) = bytes.get(base..base + HEADER) else { continue };
        if &head[2..10] != SIGNATURE {
            continue;
        }
        let big = match (head[0], head[1]) {
            (0, 20) => true,
            (20, 0) => false,
            _ => continue,
        };
        let text_len = number(bytes, base + 10, 4, big)?;
        let para_len = number(bytes, base + 14, 2, big)?;
        let free_len = number(bytes, base + 16, 2, big)?;
        let layout_len = number(bytes, base + 18, 2, big)?;
        let total = text_len.checked_add(para_len)?.checked_add(free_len)?.checked_add(layout_len)?;
        let available = bytes.len() - base;
        let text_end = text_len.min(available);
        if text_end < HEADER {
            continue;
        }
        let paras_end = (text_len + para_len).min(available);
        let layout_start = (text_len + para_len + free_len).min(available);
        let layout_end = total.min(available);
        return Some(Layout { base, big, text: base + HEADER..base + text_end, paragraphs: base + text_end..base + paras_end, layout: base + layout_start..base + layout_end, fits: total <= available });
    }
    None
}

pub fn probe(bytes: &[u8]) -> Option<(Confidence, String)> {
    let found = find(bytes)?;
    let order = if found.big { tr("QL byte order") } else { tr("Intel byte order, as Quill for the PC has it") };
    let start = if found.base == 0 { String::new() } else { tf!(", after a {}-byte QDOS file header", found.base) };
    if found.fits {
        Some((Confidence::High, tf!("the identifier vrm1qdf0 and four table lengths that fit the file ({}{})", order, start)))
    } else {
        Some((Confidence::Medium, tf!("the identifier vrm1qdf0, but the table lengths run past the end of the file ({}{})", order, start)))
    }
}

pub fn read(bytes: &[u8]) -> Doc {
    let mut doc = Doc { format: "Quill".into(), ..Doc::default() };
    let Some(found) = find(bytes) else {
        doc.problem(0, 0, tr("This isn't a Quill document: there is no vrm1qdf0 identifier in front.").into(), true);
        return doc;
    };
    // The paragraph descriptors, which say how each paragraph is justified: 14 bytes each after an 8-byte header.
    let table = &bytes[found.paragraphs.clone()];
    let element = number(table, 0, 2, found.big).unwrap_or(0);
    let used = number(table, 4, 2, found.big).unwrap_or(0);
    let mut justification: Vec<u8> = Vec::new();
    if element >= 12 {
        for i in 0..used.min(table.len() / element.max(1)) {
            // The first entry is a dummy the program doesn't use.
            if i == 0 {
                continue;
            }
            let at = 8 + i * element;
            let Some(entry) = table.get(at..at + element) else { break };
            justification.push(entry[10]);
        }
    }
    let layout = &bytes[found.layout.clone()];
    // Whether a header and a footer are switched on: the layout table's flags (0 is none).
    let flags = if found.big { (14, 15) } else { (16, 17) };
    let header_on = layout.get(flags.0).is_none_or(|f| *f != 0);
    let footer_on = layout.get(flags.1).is_none_or(|f| *f != 0);

    let mut b = Builder { width: 1, ..Builder::default() };
    let text = &bytes[found.text.clone()];
    let mut paragraph = 0usize;
    let mut para_start = true;
    let mut text_of_para = String::new();
    let mut unknown: Vec<(usize, u8)> = Vec::new();
    let mut soft_hyphens = 0usize;
    let mut justified: Option<(usize, usize)> = None;
    let mut right_hand: Option<(usize, usize)> = None;
    let mut para_at = found.text.start;
    for (i, c) in text.iter().copied().enumerate() {
        let at = found.text.start + i;
        if para_start {
            para_start = false;
            para_at = at;
            text_of_para.clear();
        }
        b.at = Some(at);
        match c {
            0x00 => {
                // The end of a paragraph; its descriptor, counted without the header and the footer, says how it's set.
                let kind = if paragraph >= 2 { justification.get(paragraph).copied() } else { None };
                if text_of_para == "\u{C}" {
                    b.block(Block::PageBreak);
                } else if paragraph == 0 {
                    let line = std::mem::take(&mut text_of_para);
                    drop_runs(&mut b);
                    if header_on && !line.trim().is_empty() {
                        b.block(Block::Header(line.trim().to_string()));
                    }
                } else if paragraph == 1 {
                    let line = std::mem::take(&mut text_of_para);
                    drop_runs(&mut b);
                    if footer_on && !line.trim().is_empty() {
                        b.block(Block::Footer(line.trim().to_string()));
                    }
                } else {
                    match kind {
                        Some(1) => b.align = Align::Centre,
                        Some(2) => justified = justified.or(Some((para_at, b.blocks_so_far()))),
                        Some(3..) => right_hand = right_hand.or(Some((para_at, b.blocks_so_far()))),
                        _ => {}
                    }
                    b.end_paragraph();
                }
                b.style = Default::default();
                paragraph += 1;
                para_start = true;
            }
            0x09 => {
                b.push('\t');
                text_of_para.push('\t');
            }
            0x0C => {
                // Alone in its paragraph this is a page break; it's a character in the text, kept by position.
                text_of_para.push('\u{C}');
            }
            0x0F => b.style.bold = !b.style.bold,
            0x10 => b.style.underline = !b.style.underline,
            0x11 => {
                b.style.subscript = !b.style.subscript;
                if b.style.subscript {
                    b.style.superscript = false;
                }
            }
            0x12 => {
                b.style.superscript = !b.style.superscript;
                if b.style.superscript {
                    b.style.subscript = false;
                }
            }
            0x1E => soft_hyphens += 1,
            _ => match qdos_char(c) {
                Some(ch) => {
                    b.push(ch);
                        text_of_para.push(ch);
                }
                None => unknown.push((at, c)),
            },
        }
    }
    // A last paragraph with no ending &00 (a document cut short) is still shown.
    if !para_start {
        doc.problem(found.text.end.saturating_sub(1), b.blocks_so_far(), tr("The text ends in the middle of a paragraph, with no end mark.").into(), false);
        if paragraph >= 2 {
            b.end_paragraph();
        }
    }
    if let Some((first, count)) = unknown.first().map(|(at, _)| (*at, unknown.len())) {
        let mut codes: Vec<String> = unknown.iter().map(|(_, c)| format!("&{c:02X}")).collect();
        codes.sort();
        codes.dedup();
        doc.problem(first, 0, tf!("{} control code(s) or character(s) Quill's notes don't describe, not carried over: {}.", count, codes.into_iter().take(8).collect::<Vec<_>>().join(" ")), false);
    }
    if soft_hyphens > 0 {
        doc.notes.push(tf!("{} soft hyphen(s) (&1E), which Quill shows only where a line breaks, are left out.", soft_hyphens));
    }
    if let Some((at, block)) = justified {
        doc.problem(at, block, tr("Paragraphs set to Quill's right justification (aligned on both margins) are shown left aligned.").into(), false);
    }
    if let Some((at, block)) = right_hand {
        doc.problem(at, block, tr("A paragraph has a justification byte beyond left, centre and right; it is shown left aligned.").into(), false);
    }
    doc.notes.push(tr("Margins, indents, tab stops, page length and line spacing are kept in Quill's tables and are not carried over.").into());
    doc.blocks = b.finish();
    doc.problems.sort_by_key(|p| p.at);
    doc
}

/// The header's and footer's runs are kept as plain text in the model, so the runs built for them are dropped.
fn drop_runs(b: &mut Builder) {
    b.end_paragraph();
    b.blocks.pop();
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::legacy_docs::{Target, to_text};

    /// The QL's character for a Unicode one, as the tests write text.
    fn ql(text: &str) -> Vec<u8> {
        text.chars()
            .map(|c| match c {
                '\u{A3}' => 0x60,
                '\u{E4}' => 0x80,
                '\u{FC}' => 0x87,
                c => c as u8,
            })
            .collect()
    }

    /// A Quill document as the notes describe it: the header, then each paragraph's text ended by &00 (the header's
    /// and footer's first), the paragraph table with its dummy first entry, the free-space table and the layout table.
    pub fn document(big: bool, paragraphs: &[(&[u8], u8)], header_flag: u8) -> Vec<u8> {
        let put = |value: usize, size: usize| -> Vec<u8> {
            let be = (value as u64).to_be_bytes();
            let mut part = be[8 - size..].to_vec();
            if !big {
                part.reverse();
            }
            part
        };
        let mut text = Vec::new();
        let mut table = Vec::new();
        table.extend(put(14, 2));
        table.extend(put(8, 2));
        table.extend(put(paragraphs.len() + 1, 2));
        table.extend(put(paragraphs.len() + 1, 2));
        table.extend([0u8; 14]);
        for (body, justification) in paragraphs {
            let offset = HEADER + text.len();
            text.extend_from_slice(body);
            text.push(0);
            table.extend(put(offset, 4));
            table.extend(put(body.len() + 1, 2));
            table.extend([0, 9, 14, 72, *justification, 1, 0, 1]);
        }
        let mut free = Vec::new();
        free.extend(put(6, 2));
        free.extend(put(4, 2));
        free.extend(put(0, 2));
        free.extend(put(4, 2));
        free.extend([0u8; 24]);
        let mut layout = vec![0u8; 22];
        layout[if big { 14 } else { 16 }] = header_flag;
        layout[if big { 15 } else { 17 }] = 2;
        let mut out = Vec::new();
        out.extend(put(20, 2));
        out.extend_from_slice(SIGNATURE);
        out.extend(put(HEADER + text.len(), 4));
        out.extend(put(table.len(), 2));
        out.extend(put(free.len(), 2));
        out.extend(put(layout.len(), 2));
        out.extend(text);
        out.extend(table);
        out.extend(free);
        out.extend(layout);
        // The file is rounded up, as Quill's are.
        out.resize(out.len().div_ceil(512) * 512, 0);
        out
    }

    /// A document with a header and footer, a centred heading with bold, a paragraph with underline, accents, the
    /// pound sign, a tab, a soft hyphen, a page break, and a blank line.
    pub fn sample() -> Vec<u8> {
        let heading = [&[0x0Fu8][..], &ql("Gr\u{FC}\u{DF}e"), &[0x0F]].concat();
        let mut body = ql("It cost \u{A3}5, as the m\u{E4}n said, and ");
        body.push(0x10);
        body.extend(ql("this"));
        body.push(0x10);
        body.extend(ql(" is underlined.\tTabbed"));
        body.push(0x1E);
        body.extend(ql(" word."));
        document(true, &[(&ql("My letter"), 0), (&ql("page nnn"), 1), (&heading, 1), (&body, 2), (&[], 0), (&[0x0C], 0), (&ql("Last paragraph."), 0)], 1)
    }

    #[test]
    fn quill_text_styles_header_footer_and_breaks() {
        let bytes = sample();
        let (confidence, why) = probe(&bytes).unwrap();
        assert_eq!(confidence, Confidence::High, "{why}");
        assert!(why.contains("vrm1qdf0") && why.contains("QL"), "{why}");
        let doc = read(&bytes);
        assert_eq!(doc.blocks[0], Block::Header("My letter".into()));
        assert_eq!(doc.blocks[1], Block::Footer("page nnn".into()));
        assert!(matches!(&doc.blocks[2], Block::Paragraph { align: Align::Centre, .. }));
        let text = to_text(&doc);
        assert!(text.contains("Gr\u{FC}\u{DF}e") || text.contains("Gr\u{FC}"), "{text}");
        assert!(text.contains("It cost \u{A3}5, as the m\u{E4}n said, and this is underlined.\tTabbed word."), "{text}");
        assert!(doc.blocks.contains(&Block::PageBreak));
        assert!(text.contains("Last paragraph."));
        let rtf = Target::Rtf.write(&doc);
        assert!(rtf.contains("{\\ul this}") && rtf.contains("{\\b "), "{rtf}");
        assert!(doc.notes.iter().any(|n| n.contains("right justification") && n.contains("At byte 0x")), "{:?}", doc.notes);
        assert!(doc.notes.iter().any(|n| n.contains("soft hyphen")));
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
        assert_eq!(&bytes[a..z], b"this");
    }

    #[test]
    fn the_pc_version_keeps_its_numbers_the_other_way_round() {
        let bytes = document(false, &[(b"", 0), (b"", 0), (b"Hello from the PC.", 0)], 0);
        let (confidence, why) = probe(&bytes).unwrap();
        assert_eq!(confidence, Confidence::High);
        assert!(why.contains("Intel"), "{why}");
        assert_eq!(to_text(&read(&bytes)).trim_end(), "Hello from the PC.");
    }

    #[test]
    fn a_qdos_file_header_in_front_is_stepped_over() {
        let mut bytes = vec![0u8; 64];
        bytes.extend(document(true, &[(b"", 0), (b"", 0), (b"Kept with its header.", 0)], 0));
        let (_, why) = probe(&bytes).unwrap();
        assert!(why.contains("64-byte"), "{why}");
        assert_eq!(to_text(&read(&bytes)).trim_end(), "Kept with its header.");
    }

    #[test]
    fn truncated_and_random_files_never_panic() {
        let bytes = sample();
        for n in 0..bytes.len().min(700) {
            let _ = probe(&bytes[..n]);
            let doc = read(&bytes[..n]);
            let _ = to_text(&doc);
        }
        // Lengths that lie.
        let mut lying = bytes.clone();
        lying[10..14].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
        lying[14..16].copy_from_slice(&[0xFF, 0xFF]);
        let _ = read(&lying);
        let mut seed = 0x1234_5678u32;
        for _ in 0..200 {
            let mut noise = bytes.clone();
            for _ in 0..8 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let at = (seed >> 8) as usize % noise.len();
                noise[at] = (seed >> 24) as u8;
            }
            let _ = read(&noise);
        }
    }

    #[test]
    fn other_files_are_not_quill() {
        assert_eq!(probe(b"Plain ASCII text of some length, vrm1qdf0 inside it, not at the start of the file."), None);
        assert_eq!(probe(&[0u8; 200]), None);
        assert_eq!(probe(&[0x00, 0x14]), None);
    }

    /// Real documents, kept by hand outside the repository: set QUILL_SAMPLES to a folder of them to check against.
    #[test]
    #[ignore]
    fn real_quill_documents_from_a_folder() {
        let Ok(dir) = std::env::var("QUILL_SAMPLES") else { return };
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let bytes = std::fs::read(&path).unwrap();
            let (confidence, why) = probe(&bytes).unwrap_or_else(|| panic!("{path:?}"));
            let doc = read(&bytes);
            println!("{path:?}: {confidence:?} {why}\n  {} blocks, notes {:?}\n  {:?}", doc.blocks.len(), doc.notes, to_text(&doc).chars().take(160).collect::<String>());
        }
    }
}
