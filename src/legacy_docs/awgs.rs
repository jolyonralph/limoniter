//! AppleWorks GS word processor documents (ProDOS file type $50 with auxiliary type $8010, "GWP"), from the Apple IIgs.
//!
//! What this reads is described by two sources:
//! - Apple's *Apple II File Type Note $50, Auxiliary Type $8010, AppleWorks GS Word Processor File*, the
//!   specification of the bytes; and
//! - Andy McFadden's CiderPress II, `FileConv/Doc/AWGS-notes.md` and `AWGS_WP.cs` (Apache License 2.0, Copyright
//!   2023 faddenSoft, github.com/fadden/CiderPress2), a working reader used for the details the note leaves open.
//!   The code here is written afresh for this module's model, so none of it is copied.
//!
//! Facts used:
//! - A 282-byte document header (its first word the version, $1011 for AppleWorks GS 1.0 to 1.1, $0006 seen in an
//!   early build; its second the header size, 282), 386 bytes of globals (the first word 2; a length-prefixed date at
//!   offset 6 and time at offset 32, saying when it was last saved), then three chunks: body, header and footer.
//! - A chunk is a count of paragraphs, that many 12-byte "save array" entries (text block, offset, attributes where
//!   1 is a page-break paragraph, ruler number, pixel height, lines), the rulers (52 bytes each: how many paragraphs,
//!   status bits for justification and spacing, margins, ten tabs), then the text blocks, each a 32-bit length then
//!   that many bytes whose first four are two word-sized lengths.
//! - A paragraph is a seven-byte header (font, style, size, colour) and bytes up to a carriage return ($0D). Inside:
//!   $01 font (a word), $02 style (a byte), $03 size, $04 colour, $05 page number, $06 date, $07 time, $09 tab; the
//!   rest is Mac OS Roman. Styles are QuickDraw's bold 1, italic 2, underline 4, outline 8, shadow $10, and the
//!   AppleWorks GS additions superscript $40 and subscript $80.
//! - Ruler status bits: $10 left, $20 centre, $40 right, $80 full justification; $01, $02 and $04 single, "one and
//!   a half" and double spacing.
//!
//! Not verified against real files: no AppleWorks GS document was among the images Limoniter had to test with, so
//! the tests use documents built byte by byte from the descriptions above. The other AppleWorks GS modules (the
//! spreadsheet, database, drawing and page layout files) have no published format and aren't read.

use super::{Align, Block, Builder, Confidence, Doc, Style};
use crate::i18n::{tf, tr};

const DOC_HEADER: usize = 282;
const GLOBALS: usize = 386;
const SAVE_ENTRY: usize = 12;
const RULER: usize = 52;
const PAGE_BREAK_PARAGRAPH: usize = 1;

fn word(bytes: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(*bytes.get(at)?) | usize::from(*bytes.get(at + 1)?) << 8)
}

struct Save {
    block: usize,
    offset: usize,
    attributes: usize,
    ruler: usize,
}

/// One chunk: its paragraphs' entries, its rulers' status bits and where its text blocks are (start and length).
struct Chunk {
    saves: Vec<Save>,
    status: Vec<usize>,
    blocks: Vec<(usize, usize)>,
    end: usize,
}

/// Finds the parts of a chunk that starts at a byte, checking that every one lies inside the file.
fn scan(bytes: &[u8], at: usize) -> Result<Chunk, String> {
    let count = word(bytes, at).ok_or_else(|| tr("The chunk's paragraph count is past the end of the file.").to_string())?;
    if count == 0 {
        return Err(tr("A chunk has no paragraphs, and every one has at least one.").into());
    }
    let mut at = at + 2;
    let table_end = at + count * SAVE_ENTRY;
    if table_end > bytes.len() {
        return Err(tr("A chunk's paragraph table runs past the end of the file.").into());
    }
    let mut saves = Vec::with_capacity(count);
    let (mut most_ruler, mut most_block) = (0, 0);
    for entry in bytes[at..table_end].as_chunks::<SAVE_ENTRY>().0 {
        let save = Save { block: word(entry, 0).unwrap_or(0), offset: word(entry, 2).unwrap_or(0), attributes: word(entry, 4).unwrap_or(0), ruler: word(entry, 6).unwrap_or(0) };
        if save.attributes != PAGE_BREAK_PARAGRAPH {
            most_ruler = most_ruler.max(save.ruler);
        }
        most_block = most_block.max(save.block);
        saves.push(save);
    }
    at = table_end;
    let rulers = most_ruler + 1;
    if at + rulers * RULER > bytes.len() {
        return Err(tr("A chunk's rulers run past the end of the file.").into());
    }
    let status = (0..rulers).map(|i| word(bytes, at + i * RULER + 2).unwrap_or(0)).collect();
    at += rulers * RULER;
    let mut blocks = Vec::new();
    for _ in 0..=most_block {
        let long = word(bytes, at).unwrap_or(0) | word(bytes, at + 2).unwrap_or(0) << 16;
        if !(4..=0xFFFF).contains(&long) {
            return Err(tf!("A text block's size ({}) isn't one this format allows.", long));
        }
        let start = at + 4;
        if start + long > bytes.len() {
            return Err(tr("A text block runs past the end of the file.").into());
        }
        blocks.push((start, long));
        at = start + long;
    }
    Ok(Chunk { saves, status, blocks, end: at })
}

/// The three chunks of a file that has them all, or why it hasn't.
fn chunks(bytes: &[u8]) -> Result<[Chunk; 3], String> {
    let first = scan(bytes, DOC_HEADER + GLOBALS)?;
    let second = scan(bytes, first.end)?;
    let third = scan(bytes, second.end)?;
    Ok([first, second, third])
}

/// Whether the header is one of AppleWorks GS's, and how many of its three checks hold.
fn header_checks(bytes: &[u8]) -> usize {
    let version = word(bytes, 0);
    usize::from(matches!(version, Some(0x1011 | 0x0006))) + usize::from(word(bytes, 2) == Some(DOC_HEADER)) + usize::from(word(bytes, DOC_HEADER) == Some(2))
}

pub fn probe(name: &str, bytes: &[u8]) -> Option<(Confidence, String)> {
    if bytes.len() < DOC_HEADER + GLOBALS + 2 || bytes.len() > super::MOST_OPENED_BYTES {
        return None;
    }
    let checks = header_checks(bytes);
    // The header size is the one that's always right; a damaged file may fail one other check.
    if checks < 2 || word(bytes, 2) != Some(DOC_HEADER) {
        return None;
    }
    let named = name.to_lowercase().ends_with(".gwp");
    let how = if named { tr(", named .gwp (ProDOS type $50, auxiliary $8010)") } else { "" };
    Some(match chunks(bytes) {
        Ok(found) if checks == 3 => {
            let paragraphs: usize = found.iter().map(|c| c.saves.len()).sum();
            (Confidence::High, tf!("a 282-byte header, 386 bytes of globals and three chunks of {} paragraph(s) that fit the file{}", paragraphs, how))
        }
        Ok(_) => (Confidence::Medium, tf!("three chunks that fit the file, but the header's version or the globals are not as AppleWorks GS writes them{}", how)),
        Err(why) => (Confidence::Medium, tf!("a header like AppleWorks GS's, but the chunks don't read: {}{}", why, how)),
    })
}

/// A Mac OS Roman byte as a character.
fn mac(c: u8) -> char {
    crate::charset::known("mac-roman").decoded[usize::from(c)]
}

/// The state kept from paragraph to paragraph so that each note is made once.
struct Seen {
    fonts: Option<usize>,
    colours: Option<usize>,
    spacing: Option<usize>,
    justification: Option<usize>,
    outline: Option<usize>,
    odd: Vec<usize>,
}

/// Reads a chunk's paragraphs into a builder.
fn paragraphs(bytes: &[u8], chunk: &Chunk, b: &mut Builder, seen: &mut Seen, doc: &mut Doc) {
    for save in &chunk.saves {
        if save.attributes == PAGE_BREAK_PARAGRAPH {
            b.block(Block::PageBreak);
            continue;
        }
        let status = chunk.status.get(save.ruler).copied().unwrap_or(0);
        let place = chunk.blocks.get(save.block).map(|(start, _)| start + save.offset).unwrap_or(0);
        if status & 0xC0 != 0 && seen.justification.is_none() {
            seen.justification = Some(place);
        }
        if status & 0x06 != 0 && seen.spacing.is_none() {
            seen.spacing = Some(place);
        }
        let align = if status & 0x20 != 0 { Align::Centre } else { Align::Left };
        let Some(&(start, long)) = chunk.blocks.get(save.block) else {
            doc.problem(0, b.blocks_so_far(), tr("A paragraph names a text block that isn't there.").into(), false);
            continue;
        };
        let end = start + long;
        let mut at = start + save.offset;
        if at + 7 > end {
            doc.problem(start, b.blocks_so_far(), tr("A paragraph starts outside its text block.").into(), false);
            continue;
        }
        let first = ((), bytes[at + 2], bytes[at + 4]);
        set_style(b, first.1, place, seen);
        if first.2 > 15 && seen.colours.is_none() {
            seen.colours = Some(place);
        }
        at += 7;
        let mut closed = false;
        while at < end {
            let c = bytes[at];
            b.at = Some(at);
            at += 1;
            match c {
                0x0D => {
                    b.align = align;
                    b.end_paragraph();
                    closed = true;
                    break;
                }
                0x01 => {
                    seen.fonts.get_or_insert(at - 1);
                    at += 2;
                }
                0x02 => {
                    if let Some(&s) = bytes.get(at).filter(|_| at < end) {
                        set_style(b, s, at - 1, seen);
                    }
                    at += 1;
                }
                0x03 => {
                    seen.fonts.get_or_insert(at - 1);
                    at += 1;
                }
                0x04 => {
                    seen.colours.get_or_insert(at - 1);
                    at += 1;
                }
                0x05 => "[page number]".chars().for_each(|x| b.push(x)),
                0x06 => "[date]".chars().for_each(|x| b.push(x)),
                0x07 => "[time]".chars().for_each(|x| b.push(x)),
                0x09 => b.push('\t'),
                0x00..=0x1F => seen.odd.push(at - 1),
                _ => b.push(mac(c)),
            }
        }
        if !closed {
            doc.problem(at.min(end), b.blocks_so_far(), tr("A paragraph ends without its carriage return; it's closed here.").into(), false);
            b.align = align;
            b.end_paragraph();
        }
    }
}

fn set_style(b: &mut Builder, bits: u8, place: usize, seen: &mut Seen) {
    b.style = Style { bold: bits & 1 != 0, italic: bits & 2 != 0, underline: bits & 4 != 0, superscript: bits & 0x40 != 0, subscript: bits & 0x80 != 0, ..Style::default() };
    if bits & 0x18 != 0 {
        seen.outline.get_or_insert(place);
    }
}

/// A header or footer chunk as one line of text, or nothing if it holds only blank paragraphs.
fn plain(bytes: &[u8], chunk: &Chunk, seen: &mut Seen, doc: &mut Doc) -> String {
    let mut b = Builder { width: 1, ..Builder::default() };
    paragraphs(bytes, chunk, &mut b, seen, doc);
    let lines: Vec<String> = b
        .finish()
        .iter()
        .filter_map(|block| match block {
            Block::Paragraph { runs, .. } => Some(super::paragraph_text(runs).trim().to_string()),
            _ => None,
        })
        .filter(|l| !l.is_empty())
        .collect();
    lines.join(" / ")
}

pub fn read(bytes: &[u8]) -> Result<Doc, String> {
    if bytes.len() < DOC_HEADER + GLOBALS + 2 || header_checks(bytes) < 2 || word(bytes, 2) != Some(DOC_HEADER) {
        return Err(tr("This isn't an AppleWorks GS word processor file: its header is missing.").into());
    }
    let mut doc = Doc { format: "AppleWorks GS".into(), ..Doc::default() };
    let (date_length, time_length) = (usize::from(bytes[DOC_HEADER + 6]), usize::from(bytes[DOC_HEADER + 32]));
    if date_length < 26 && time_length < 10 {
        let date: String = bytes[DOC_HEADER + 7..DOC_HEADER + 7 + date_length].iter().map(|c| char::from(*c)).collect();
        let time: String = bytes[DOC_HEADER + 33..DOC_HEADER + 33 + time_length].iter().map(|c| char::from(*c)).collect();
        if !date.trim().is_empty() {
            doc.notes.push(tf!("Last saved {} at {}.", date, time));
        }
    }
    let mut seen = Seen { fonts: None, colours: None, spacing: None, justification: None, outline: None, odd: Vec::new() };
    let mut b = Builder { width: 1, ..Builder::default() };
    match chunks(bytes) {
        Ok([body, header, footer]) => {
            let (head, foot) = (plain(bytes, &header, &mut seen, &mut doc), plain(bytes, &footer, &mut seen, &mut doc));
            if !head.is_empty() {
                b.block(Block::Header(head));
            }
            if !foot.is_empty() {
                b.block(Block::Footer(foot));
            }
            paragraphs(bytes, &body, &mut b, &mut seen, &mut doc);
        }
        Err(why) => {
            // The body is read alone if it's whole: it comes first, and the header and footer may be what's damaged.
            match scan(bytes, DOC_HEADER + GLOBALS) {
                Ok(body) => {
                    paragraphs(bytes, &body, &mut b, &mut seen, &mut doc);
                    doc.problem(body.end, b.blocks_so_far(), tf!("The header and footer after the body don't read, so they're left out: {}", why), true);
                }
                Err(body_why) => {
                    doc.problem(DOC_HEADER + GLOBALS, 0, tf!("The document can't be read from here: {}", body_why), true);
                }
            }
        }
    }
    for (place, what) in [
        (seen.fonts, tr("font and size changes")),
        (seen.colours, tr("text colours")),
        (seen.spacing, tr("line spacing settings")),
        (seen.justification, tr("right and full justification settings")),
        (seen.outline, tr("outline and shadow styles")),
    ] {
        if let Some(place) = place {
            doc.problem(place, 0, tf!("AppleWorks GS' {} aren't carried over (the first is here).", what), false);
        }
    }
    if let Some(first) = seen.odd.first() {
        let places: Vec<String> = seen.odd.iter().take(8).map(|p| format!("0x{p:X}")).collect();
        doc.problem(*first, 0, tf!("{} control code(s) the text doesn't use, at {}", seen.odd.len(), places.join(", ")), false);
    }
    doc.blocks = b.finish();
    doc.problems.sort_by_key(|p| p.at);
    Ok(doc)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::legacy_docs::{Target, to_text};

    fn le(v: usize, n: usize) -> Vec<u8> {
        (0..n).map(|i| (v >> (8 * i)) as u8).collect()
    }

    /// A paragraph as the file keeps it: its seven-byte header, then the bytes, then the carriage return.
    fn paragraph(style: u8, body: &[u8]) -> Vec<u8> {
        let mut p = [le(0x0016, 2), vec![style, 12, 0], le(0, 2)].concat();
        p.extend_from_slice(body);
        p.push(0x0D);
        p
    }

    /// A chunk of paragraphs, each given with its ruler's status bits, as one text block; a page break is `None`.
    fn chunk(items: &[Option<(u16, Vec<u8>)>]) -> Vec<u8> {
        let mut text = vec![0u8; 4];
        let mut table = Vec::new();
        let mut statuses: Vec<u16> = Vec::new();
        for item in items {
            match item {
                None => table.extend([le(0, 2), le(0, 2), le(1, 2), le(0, 2), le(0, 2), le(0, 2)].concat()),
                Some((status, bytes)) => {
                    let ruler = statuses.iter().position(|s| s == status).unwrap_or_else(|| {
                        statuses.push(*status);
                        statuses.len() - 1
                    });
                    table.extend([le(0, 2), le(text.len(), 2), le(0, 2), le(ruler, 2), le(14, 2), le(1, 2)].concat());
                    text.extend_from_slice(bytes);
                }
            }
        }
        let mut out = le(items.len(), 2);
        out.extend(table);
        for status in &statuses {
            let mut ruler = [le(1, 2), le(usize::from(*status), 2), le(0, 2), le(0, 2), le(480, 2), le(1, 2)].concat();
            ruler.resize(RULER, 0);
            out.extend(ruler);
        }
        if statuses.is_empty() {
            out.extend(vec![0u8; RULER]);
        }
        let size = text.len();
        text[0..2].copy_from_slice(&le(size, 2));
        text[2..4].copy_from_slice(&le(size, 2));
        out.extend(le(size, 4));
        out.extend(text);
        out
    }

    /// A document with a body of a centred title, bold and italic words, a tab, a page break and a date mark, a header
    /// and a footer.
    pub fn sample() -> Vec<u8> {
        let mut f = [le(0x1011, 2), le(DOC_HEADER, 2)].concat();
        f.resize(DOC_HEADER, 0);
        let mut globals = vec![0u8; GLOBALS];
        globals[0] = 2;
        globals[6] = 10;
        globals[7..17].copy_from_slice(b"17-Dec-26 ");
        globals[32] = 5;
        globals[33..38].copy_from_slice(b"07:30");
        f.extend(globals);
        let styled = [b"Plain, ".to_vec(), vec![2, 1], b"bold".to_vec(), vec![2, 2], b" italic".to_vec(), vec![2, 0], b" caf".to_vec(), vec![0x8E], b" and a tab".to_vec(), vec![9], b"here, \xA5 bullet.".to_vec()].concat();
        f.extend(chunk(&[Some((0x20, paragraph(0, b"A Title"))), Some((0x10, paragraph(0, &styled))), None, Some((0x10, paragraph(0x40, b"After the break, page ")))]));
        f.extend(chunk(&[Some((0x10, paragraph(0, b"Head")))]));
        f.extend(chunk(&[Some((0x10, paragraph(0, &[b"Page ".to_vec(), vec![5]].concat())))]));
        f
    }

    #[test]
    fn appleworks_gs_text_styles_and_layout() {
        let bytes = sample();
        let (confidence, why) = probe("LETTER.gwp", &bytes).unwrap();
        assert_eq!(confidence, Confidence::High, "{why}");
        assert!(why.contains("three chunks") && why.contains("gwp"), "{why}");
        let doc = read(&bytes).unwrap();
        assert_eq!(doc.blocks[0], Block::Header("Head".into()));
        assert_eq!(doc.blocks[1], Block::Footer("Page [page number]".into()));
        let text = to_text(&doc);
        assert!(text.contains("A Title\n"), "{text}");
        assert!(text.contains("Plain, bold italic caf\u{E9} and a tab\there, \u{2022} bullet."), "{text}");
        assert!(doc.blocks.iter().any(|b| matches!(b, Block::PageBreak)));
        assert!(doc.blocks.iter().any(|b| matches!(b, Block::Paragraph { align: Align::Centre, .. })));
        let rtf = Target::Rtf.write(&doc);
        assert!(rtf.contains("{\\b bold}") && rtf.contains("{\\i  italic}"), "{rtf}");
        assert!(doc.notes.iter().any(|n| n.contains("Last saved 17-Dec-26")), "{:?}", doc.notes);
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
    fn a_damaged_header_and_footer_leave_the_body_readable() {
        let bytes = sample();
        let body_end = scan(&bytes, DOC_HEADER + GLOBALS).unwrap().end;
        let doc = read(&bytes[..body_end + 3]).unwrap();
        assert!(to_text(&doc).contains("A Title"));
        assert!(doc.problems.iter().any(|p| p.stopped));
        assert_eq!(probe("x", &bytes[..body_end + 3]).unwrap().0, Confidence::Medium);
    }

    #[test]
    fn other_files_are_not_taken_for_appleworks_gs() {
        assert_eq!(probe("a.txt", &[b'x'; 800]), None);
        assert_eq!(probe("a", &[0u8; 800]), None);
        // A header with the right size but nothing else.
        let mut f = vec![0u8; 800];
        f[2] = 0x1A;
        f[3] = 0x01;
        assert_eq!(probe("a", &f), None);
        assert!(read(&[1, 2, 3]).is_err());
    }

    #[test]
    fn nothing_panics_on_truncations_or_random_bytes() {
        let bytes = sample();
        for n in 0..bytes.len() {
            let _ = probe("x", &bytes[..n]);
            let _ = read(&bytes[..n]);
        }
        let mut seed = 0x9E37_79B9u32;
        for _ in 0..300 {
            let mut f = bytes.clone();
            for _ in 0..8 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let at = (seed >> 8) as usize % f.len();
                f[at] = (seed >> 24) as u8;
            }
            let _ = probe("x", &f);
            let _ = read(&f);
        }
    }
}
