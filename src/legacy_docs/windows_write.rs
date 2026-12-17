//! Windows Write documents (.WRI), from Windows 1.0 to 3.11 and NT's Write.
//!
//! What this reads is Microsoft's own description, "Write File Format" (the Windows 3.x Programmer's Reference text,
//! as kept at msxnet.org/word2rtf/formats/write.txt with a few later additions), read as a description and not copied:
//! - A 128-byte header: `wIdent` 0xBE31 (0xBE32 when the file holds OLE objects), `dty` 0, `wTool` 0xAB00, `fcMac` (the
//!   file offset after the last character of text, counting the 128 header bytes) at byte 14, and the page numbers
//!   (128-byte pages) of the paragraph information, footnote table, section property, section table, page table and
//!   font table, ending with `pnMac` at byte 96. A `pnMac` of 0 means the file is Word for DOS's, which shares the rest of
//!   the layout; it isn't claimed here.
//! - The text starts at byte 128 in the Windows character set (ANSI, code page 1252 in the West), CR LF ending a
//!   paragraph, 12 a page break, 9 a tab, 31 a soft hyphen. Pictures and OLE objects are bytes of the text stream, one
//!   picture per paragraph, marked by a flag in the paragraph's properties.
//! - Character information pages start at `pnChar = (fcMac + 127) / 128` and paragraph pages at `pnPara`. A page holds
//!   `fcFirst` (4 bytes), up to 18 six-byte FODs (`fcLim` 4 bytes, `bfprop` 2 bytes: where the property bytes are,
//!   from the first FOD, or 0xFFFF for the defaults), the properties and, in byte 127, the number of FODs. A property
//!   is a count byte and then the leading bytes of a CHP or PAP: for characters bold (bit 0) and italic (bit 1) with the
//!   font number above, half-point size, underline (bit 0 of the third), the "(page)" mark (bit 6 of it) and the
//!   position (1 to 127 superscript, 128 to 255 subscript); for paragraphs the justification (low two bits of the
//!   second byte), indents and line spacing in twips, a header and footer flag and a picture flag in byte 16.
//! - The font table (`pnFfntb`) lists the face names; headers and footers are paragraphs at the start of the document.
//!
//! Checked against nine real files, which were not kept (see the notes that came with this reader). Write 3.0 files
//! sometimes have an `fcLim` past `fcMac`; it's cut back. Fonts, sizes, indents, tab stops and line spacing are
//! what the model has no place for: they are named in the notes.

use super::{Align, Block, Builder, Confidence, Doc};
use crate::i18n::{tf, tr};

const PAGE: usize = 128;
const MAX_PAGES: usize = 8192;

fn word(bytes: &[u8], at: usize) -> usize {
    bytes.get(at..at + 2).map_or(0, |b| usize::from(u16::from_le_bytes([b[0], b[1]])))
}

fn long(bytes: &[u8], at: usize) -> usize {
    bytes.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

/// Whether this is a Write file, and the evidence in words. Word for DOS has the same header with no page count.
pub fn probe(bytes: &[u8]) -> Option<(Confidence, String)> {
    if bytes.len() < PAGE {
        return None;
    }
    let ident = word(bytes, 0);
    if !matches!(ident, 0xBE31 | 0xBE32) || word(bytes, 2) != 0 || word(bytes, 4) != 0xAB00 {
        return None;
    }
    if word(bytes, 96) == 0 {
        // Word for DOS has this header with no page count. Some Write files have none either (one of the files this was
        // checked against), so when the pages add up it's a guess, and a Medium one.
        let (fc_mac, pn_para) = (long(bytes, 14), word(bytes, 18));
        return (fc_mac > PAGE && fc_mac <= bytes.len() && pn_para >= fc_mac.div_ceil(PAGE) && pn_para * PAGE < bytes.len())
            .then(|| (Confidence::Medium, tr("Write's header (0xBE31, tool 0xAB00) with no page count, so it may be Word for DOS").into()));
    }
    let version = if ident == 0xBE32 { "3.1, with OLE objects possible" } else { "up to 3.0" };
    Some((Confidence::High, tf!("Write's header (0x{:04X}, tool 0xAB00) and a page count: Write {}", ident, version)))
}

/// One run of characters or one paragraph: where it ends, and its property bytes.
struct Fod<'a> {
    lim: usize,
    prop: &'a [u8],
}

/// The FODs of the pages from `first` up to `end`, in order.
fn fods(bytes: &[u8], first: usize, end: usize) -> Vec<Fod<'_>> {
    let mut out = Vec::new();
    for page in first..end.min(first + MAX_PAGES) {
        let base = page * PAGE;
        if base + PAGE > bytes.len() {
            break;
        }
        let count = usize::from(bytes[base + 127]);
        for i in 0..count {
            let at = base + 4 + 6 * i;
            if at + 6 > base + 127 {
                break;
            }
            let lim = long(bytes, at);
            let bf = word(bytes, at + 4);
            let prop = if bf == 0xFFFF || base + 4 + bf >= base + 127 {
                &[][..]
            } else {
                let p = base + 4 + bf;
                let cch = usize::from(bytes[p]);
                &bytes[p + 1..(p + 1 + cch).min(base + 127)]
            };
            out.push(Fod { lim, prop });
        }
    }
    out
}

/// The face names of the font table.
fn font_names(bytes: &[u8], page: usize, end: usize) -> Vec<String> {
    let mut names = Vec::new();
    if page >= end || page * PAGE + 2 > bytes.len() {
        return names;
    }
    let mut at = page * PAGE;
    let count = word(bytes, at).min(256);
    at += 2;
    while names.len() < count && at + 2 <= bytes.len() {
        let size = word(bytes, at);
        if size == 0 {
            break;
        }
        if size == 0xFFFF {
            at = (at + 2).div_ceil(PAGE) * PAGE;
            continue;
        }
        let Some(entry) = bytes.get(at + 2..at + 2 + size) else { break };
        let name: Vec<u8> = entry.iter().skip(1).take_while(|b| **b != 0).copied().collect();
        names.push(name.iter().map(|b| crate::ansi_art::glyph(crate::charset::known("windows-1252"), *b)).collect());
        at += 2 + size;
    }
    names
}

/// What a paragraph's properties say.
#[derive(Default)]
struct Para {
    align: u8,
    picture: bool,
    header: bool,
    footer: bool,
    /// Indents, tab stops or line spacing other than the defaults.
    layout: bool,
}

fn para_props(p: &[u8]) -> Para {
    let at = |i: usize| p.get(i).copied().unwrap_or(0);
    let signed = |i: usize| u16::from_le_bytes([at(i), at(i + 1)]);
    let rhc = at(16);
    Para {
        align: at(1) & 3,
        picture: rhc & 0x10 != 0,
        header: rhc & 0x06 != 0 && rhc & 1 == 0,
        footer: rhc & 0x06 != 0 && rhc & 1 != 0,
        layout: signed(4) != 0 || signed(6) != 0 || signed(8) != 0 || (signed(10) != 0 && signed(10) != 240) || (p.len() > 22 && p[22..].chunks(4).any(|t| t.len() >= 2 && u16::from_le_bytes([t[0], t[1]]) != 0)),
    }
}

pub fn read(bytes: &[u8]) -> Doc {
    let mut doc = Doc { format: "Windows Write".into(), ..Doc::default() };
    if bytes.len() < PAGE || !matches!(word(bytes, 0), 0xBE31 | 0xBE32) {
        doc.notes.push(tr("This isn't a Windows Write file: its header is missing.").into());
        return doc;
    }
    let fc_mac = long(bytes, 14).clamp(PAGE, bytes.len());
    let (pn_para, pn_fntb, pn_sep, pn_setb, pn_ffntb, pn_mac) = (word(bytes, 18), word(bytes, 20), word(bytes, 22), word(bytes, 24), word(bytes, 28), word(bytes, 96));
    let pn_char = long(bytes, 14).div_ceil(PAGE);
    let chars = fods(bytes, pn_char, pn_para);
    let paras = fods(bytes, pn_para, pn_fntb);
    let mut b = Builder { width: 1, ..Builder::default() };
    let mut pending: Vec<(usize, usize, String)> = Vec::new();
    let (mut layout_at, mut pictures, mut right_aligned, mut fonts_at) = (None, 0usize, false, None);
    let mut ci = 0;
    // The paragraphs, then whatever text no paragraph covers, as one with the defaults.
    let mut ranges: Vec<(usize, usize, Para)> = Vec::new();
    let mut pos = PAGE;
    for p in &paras {
        let lim = p.lim.min(fc_mac);
        if lim > pos {
            ranges.push((pos, lim, para_props(p.prop)));
            pos = lim;
        }
    }
    if pos < fc_mac {
        ranges.push((pos, fc_mac, Para::default()));
    }
    for (start, end, para) in ranges {
        if para.layout && layout_at.is_none() {
            layout_at = Some((start, b.blocks_so_far()));
        }
        if para.picture {
            pictures += 1;
            let body = &bytes[start..end];
            let what = match word(body, 0) {
                0xE3 => tr("a bitmap"),
                0xE4 => tr("an OLE object"),
                _ => tr("a metafile picture"),
            };
            if pictures <= 16 {
                pending.push((start, b.blocks_so_far(), tf!("{} of {} bytes isn't carried over.", what, end - start)));
            }
            continue;
        }
        b.align = if para.align == 1 { Align::Centre } else { Align::Left };
        right_aligned |= matches!(para.align, 2 | 3);
        let mut text = String::new();
        let mut broke = false;
        for (i, &c) in bytes.iter().enumerate().take(end).skip(start) {
            while ci + 1 < chars.len() && chars[ci].lim <= i {
                ci += 1;
            }
            let cp = chars.get(ci).map_or(&[][..], |f| f.prop);
            let at = |n: usize| cp.get(n).copied().unwrap_or(0);
            b.style.bold = at(1) & 1 != 0;
            b.style.italic = at(1) & 2 != 0;
            b.style.underline = at(3) & 1 != 0;
            b.style.superscript = (1..=127).contains(&at(5));
            b.style.subscript = at(5) >= 128;
            if fonts_at.is_none() && ((at(2) != 0 && at(2) != 24) || (at(1) >> 2) != 0 || at(4) & 7 != 0) {
                fonts_at = Some((i, b.blocks_so_far()));
            }
            b.at = Some(i);
            let mut shown = None;
            match c {
                0x0D => continue,
                0x0A => {
                    if para.header || para.footer {
                        let line = std::mem::take(&mut text);
                        if !line.trim().is_empty() {
                            b.block(if para.header { Block::Header(line) } else { Block::Footer(line) });
                        }
                    } else if !(broke && b.current().is_empty()) {
                        b.end_paragraph();
                    }
                    broke = false;
                    continue;
                }
                0x0C => {
                    b.block(Block::PageBreak);
                    broke = true;
                    continue;
                }
                0x09 => shown = Some('\t'),
                0x01 if at(3) & 0x40 != 0 => {
                    if para.header || para.footer {
                        text.push_str("(page)");
                    } else {
                        for ch in "(page)".chars() {
                            b.push(ch);
                        }
                    }
                    continue;
                }
                0..=0x1F => continue,
                _ => {}
            }
            let ch = shown.unwrap_or_else(|| crate::ansi_art::glyph(crate::charset::known("windows-1252"), c));
            if para.header || para.footer {
                text.push(ch);
            } else {
                b.push(ch);
            }
        }
        // Text that ends with no return of its own still counts as a paragraph.
        if para.header || para.footer {
            if !text.trim().is_empty() {
                b.block(if para.header { Block::Header(text) } else { Block::Footer(text) });
            }
        } else if !b.current().is_empty() {
            b.end_paragraph();
        }
    }
    doc.blocks = b.finish();
    if let Some((at, block)) = layout_at {
        pending.push((at, block, tr("Indents, tab stops and line spacing aren't carried over; this is the first paragraph that has them.").into()));
    }
    if let Some((at, block)) = fonts_at {
        let names = font_names(bytes, pn_ffntb, pn_mac);
        let list = if names.is_empty() { String::new() } else { tf!(" (the document names {})", names.join(", ")) };
        pending.push((at, block, tf!("Fonts and sizes aren't carried over{}; this is the first text that has them.", list)));
    }
    pending.sort_by_key(|p| p.0);
    for (at, block, text) in pending {
        doc.problem(at, block, text, false);
    }
    if pictures > 16 {
        doc.notes.push(tf!("{} more pictures aren't carried over.", pictures - 16));
    }
    // Write on a Japanese, Chinese or Korean Windows saves its text in that Windows' double-byte code page.
    let text = &bytes[PAGE.min(bytes.len())..fc_mac];
    let high = text.iter().filter(|c| **c >= 0x80).count();
    let pairs = text.windows(2).filter(|w| matches!(w[0], 0x81..=0x9F | 0xE0..=0xFC) && matches!(w[1], 0x40..=0x7E | 0x80..=0xFC)).count();
    if high >= 16 && pairs * 4 >= high {
        doc.notes.push(tr("Much of the text looks like a double-byte code page (Japanese, Chinese or Korean), which is shown here as Western text, so it will look garbled.").into());
    }
    if right_aligned {
        doc.notes.push(tr("Right-aligned and justified paragraphs are shown left-aligned.").into());
    }
    if pn_sep < pn_setb {
        doc.notes.push(tr("The page size and margins aren't carried over.").into());
    }
    doc
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::{Target, to_text};
    use super::*;

    /// A file page of 128 bytes holding FODs and their property bytes: `(fcLim, property bytes)` each.
    fn page(first: usize, items: &[(usize, Option<Vec<u8>>)]) -> Vec<u8> {
        let mut page = vec![0u8; PAGE];
        page[..4].copy_from_slice(&(first as u32).to_le_bytes());
        let mut props_at = 4 + 6 * items.len();
        // The same property bytes are written once and pointed at again, as Write does to save room.
        let mut written: Vec<(Vec<u8>, usize)> = Vec::new();
        for (i, (lim, prop)) in items.iter().enumerate() {
            page[4 + 6 * i..8 + 6 * i].copy_from_slice(&(*lim as u32).to_le_bytes());
            let bf = match prop {
                None => 0xFFFF,
                Some(p) => match written.iter().find(|w| &w.0 == p) {
                    Some(w) => w.1,
                    None => {
                        page[props_at] = p.len() as u8;
                        page[props_at + 1..props_at + 1 + p.len()].copy_from_slice(p);
                        written.push((p.clone(), props_at - 4));
                        props_at += 1 + p.len();
                        props_at - 1 - p.len() - 4
                    }
                },
            };
            page[8 + 6 * i..10 + 6 * i].copy_from_slice(&(bf as u16).to_le_bytes());
        }
        page[127] = items.len() as u8;
        page
    }

    /// A character property: bold, italic, underline, half points, position, font number.
    fn chp(bold: bool, italic: bool, underline: bool, size: u8, position: u8, font: u8) -> Vec<u8> {
        vec![0, u8::from(bold) | u8::from(italic) << 1 | font << 2, size, u8::from(underline), 0, position]
    }

    /// A paragraph property of the given justification, indent and a header/footer/picture byte.
    fn pap(jc: u8, left: u16, rhc: u8) -> Vec<u8> {
        let mut p = vec![0u8; 17];
        p[1] = jc;
        p[6..8].copy_from_slice(&left.to_le_bytes());
        p[10..12].copy_from_slice(&240u16.to_le_bytes());
        p[16] = rhc;
        p
    }

    /// A Write 3.0 file made as the format says: header, text, character page, paragraph page, font table.
    pub fn build(ident: u16, text: &[u8], chars: &[(usize, Option<Vec<u8>>)], paras: &[(usize, Option<Vec<u8>>)]) -> Vec<u8> {
        let fc_mac = PAGE + text.len();
        let pn_char = fc_mac.div_ceil(PAGE);
        let mut file = vec![0u8; pn_char * PAGE];
        file[0..2].copy_from_slice(&ident.to_le_bytes());
        file[4..6].copy_from_slice(&0xAB00u16.to_le_bytes());
        file[14..18].copy_from_slice(&(fc_mac as u32).to_le_bytes());
        file[PAGE..PAGE + text.len()].copy_from_slice(text);
        let pages = |v: &[(usize, Option<Vec<u8>>)]| page(PAGE, v);
        file.extend(pages(chars));
        file.extend(pages(paras));
        let pn_para = pn_char + 1;
        let pn_fntb = pn_para + 1;
        // The font table: two faces.
        let mut fonts = vec![2, 0];
        for (family, name) in [(0x20u8, "Arial"), (0x10, "Times New Roman")] {
            fonts.extend((name.len() as u16 + 2).to_le_bytes());
            fonts.push(family);
            fonts.extend(name.bytes());
            fonts.push(0);
        }
        fonts.resize(PAGE, 0);
        file.extend(fonts);
        let pn_mac = pn_fntb + 1;
        for (at, v) in [(18, pn_para), (20, pn_fntb), (22, pn_fntb), (24, pn_fntb), (26, pn_fntb), (28, pn_fntb), (96, pn_mac)] {
            file[at..at + 2].copy_from_slice(&(v as u16).to_le_bytes());
        }
        file
    }

    pub fn sample() -> Vec<u8> {
        // "Page (page)" header, a title in bold centred, a paragraph with italic and underline and a superscript, a
        // page break, then an indented paragraph with an accented letter and a pound sign.
        let mut t: Vec<u8> = Vec::new();
        let mut marks: Vec<usize> = Vec::new();
        let mut add = |s: &[u8], marks: &mut Vec<usize>| {
            t.extend(s);
            marks.push(PAGE + t.len());
        };
        add(b"Letter \x01\r\n", &mut marks); // header, with the page number mark
        add(b"Dear Sir\r\n", &mut marks);
        add(b"The cost is \xA35 for caf\xE9 x2 here.\r\n", &mut marks);
        add(b"\x0C\r\n", &mut marks);
        add(b"Indented\ttext.\r\n", &mut marks);
        // Character runs: "Dear Sir" bold; "cost" italic; "caf\xE9" underlined; "2" superscript.
        let s = |at: usize| PAGE + at;
        let dear = s(b"Letter \x01\r\n".len());
        let line3 = marks[1];
        let cost = line3 + 4;
        let caf = line3 + b"The cost is \xA35 for ".len();
        let two = caf + 4 + 2;
        let plain = chp(false, false, false, 24, 0, 0);
        let mut special = chp(false, false, false, 24, 0, 0);
        special[3] = 0x40;
        let chars = vec![
            (dear - 3, Some(plain.clone())),
            (dear - 2, Some(special.clone())),
            (dear, Some(plain.clone())),
            (dear + 8, Some(chp(true, false, false, 24, 0, 0))),
            (cost, Some(plain.clone())),
            (cost + 4, Some(chp(false, true, false, 24, 0, 0))),
            (caf, Some(plain.clone())),
            (caf + 4, Some(chp(false, false, true, 24, 0, 0))),
            (two, Some(plain.clone())),
            (two + 1, Some(chp(false, false, false, 24, 6, 0))),
            (PAGE + t.len(), None),
        ];
        let paras = vec![
            (marks[0], Some(pap(0, 0, 0x02))),
            (marks[1], Some(pap(1, 0, 0))),
            (marks[2], Some(pap(0, 0, 0))),
            (marks[3], None),
            (marks[4], Some(pap(0, 720, 0))),
        ];
        build(0xBE31, &t, &chars, &paras)
    }

    #[test]
    fn a_write_document_reads_with_its_text_styles_header_and_page_break() {
        let bytes = sample();
        let (confidence, why) = probe(&bytes).unwrap();
        assert_eq!(confidence, Confidence::High);
        assert!(why.contains("0xBE31"), "{why}");
        let doc = read(&bytes);
        assert_eq!(doc.blocks[0], Block::Header("Letter (page)".into()));
        let md = Target::Markdown.write(&doc);
        assert!(md.contains("**Dear Sir**"), "{md}");
        assert!(md.contains("*cost*") && md.contains("<u>caf\u{E9}</u>") && md.contains("\u{A3}5"), "{md}");
        assert!(md.contains("---"), "page break: {md}");
        assert!(md.contains("Indented\ttext."), "{md}");
        assert!(Target::Rtf.write(&doc).contains("{\\b "));
        assert!(doc.notes.iter().any(|n| n.contains("Indents, tab stops")), "{:?}", doc.notes);
        assert!(!to_text(&doc).contains('\r'));
    }

    #[test]
    fn centred_text_and_a_blank_paragraph() {
        let text = b"Title\r\n\r\nBody\r\n";
        let paras = vec![(PAGE + 7, Some(pap(1, 0, 0))), (PAGE + 9, None), (PAGE + text.len(), None)];
        let doc = read(&build(0xBE32, text, &[(PAGE + text.len(), None)], &paras));
        assert_eq!(to_text(&doc), "Title\n\nBody\n");
        assert!(matches!(&doc.blocks[0], Block::Paragraph { align: Align::Centre, .. }));
        assert!(matches!(&doc.blocks[1], Block::Paragraph { runs, .. } if runs.is_empty()));
    }

    #[test]
    fn a_picture_paragraph_is_a_note_with_its_offset() {
        let mut text = b"Before\r\n".to_vec();
        let picture_at = PAGE + text.len();
        text.extend([0xE3, 0, 1, 2, 3, 4, 5, 6, 0x0D, 0x0A]);
        let end = PAGE + text.len();
        let paras = vec![(picture_at, None), (end, Some(pap(0, 0, 0x10)))];
        let doc = read(&build(0xBE31, &text, &[(end, None)], &paras));
        assert_eq!(to_text(&doc), "Before\n");
        assert_eq!(doc.problems.len(), 1);
        assert_eq!(doc.problems[0].at, picture_at);
        assert!(doc.problems[0].text.contains("a bitmap"), "{:?}", doc.problems);
    }

    #[test]
    fn fonts_and_sizes_are_named_in_the_notes() {
        let text = b"Big text\r\n";
        let chars = vec![(PAGE + text.len(), Some(chp(false, false, false, 48, 0, 1)))];
        let paras = vec![(PAGE + text.len(), None)];
        let doc = read(&build(0xBE31, text, &chars, &paras));
        assert!(doc.notes.iter().any(|n| n.contains("Arial") && n.contains("Times New Roman")), "{:?}", doc.notes);
    }

    #[test]
    fn word_for_dos_plain_text_and_other_files_are_not_write() {
        let mut word = sample();
        word[96] = 0;
        word[97] = 0;
        let (confidence, why) = probe(&word).unwrap();
        assert_eq!(confidence, Confidence::Medium, "no page count: Word for DOS may share the header: {why}");
        word[18] = 0;
        assert!(probe(&word).is_none(), "and the pages don't add up");
        assert!(probe(b"Just some text").is_none());
        assert!(probe(&[0u8; 300]).is_none());
        let mut ident_only = vec![0u8; 200];
        ident_only[0] = 0x31;
        ident_only[1] = 0xBE;
        assert!(probe(&ident_only).is_none());
    }

    #[test]
    fn damaged_files_never_panic() {
        let good = sample();
        for n in 0..good.len() {
            let _ = read(&good[..n]);
        }
        let mut x: u32 = 99;
        for round in 0..300 {
            let mut bytes = good.clone();
            for _ in 0..(1 + round % 12) {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let at = (x >> 8) as usize % bytes.len();
                bytes[at] = (x >> 24) as u8;
            }
            let _ = read(&bytes);
        }
        let mut huge = good;
        huge[14..18].copy_from_slice(&u32::MAX.to_le_bytes());
        huge[18..20].copy_from_slice(&0xFFFFu16.to_le_bytes());
        huge[20..22].copy_from_slice(&0xFFFFu16.to_le_bytes());
        let _ = read(&huge);
    }
}
