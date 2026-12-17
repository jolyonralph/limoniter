//! An old word processor's document shown as a page: its conversion to RTF in a read-only buffer for the visual RTF
//! view, the original bytes in a hex view beside it, and the link between the two. A selection of text on the page
//! shows the bytes it came from, and a selection of bytes shows its text, by the source ranges the readers keep in
//! each run.
//!
//! The file itself is never written from here: the page only reads the bytes it's given.

use crate::hex_buffer::HexBuffer;
use crate::legacy_docs::{self, Block, Doc, Kind, Probe, Run, Style};
use crate::text_buffer::TextBuffer;
use crate::visual_rtf_view::{self, RtfState};

/// One paragraph of the page as the model has it, and where it is in the page's plain text.
struct LinkPara {
    /// The first character of the paragraph in the page's plain text.
    page_start: usize,
    length: usize,
    /// Each run: its first character and length in the paragraph, and the bytes it came from.
    runs: Vec<(usize, usize, Option<(usize, usize)>)>,
}

/// Which characters of the page come from which bytes of the file.
#[derive(Default)]
pub struct Link {
    paras: Vec<LinkPara>,
}

fn run_chars(run: &Run) -> usize {
    run.text.chars().count()
}

impl Link {
    /// Matches the model's paragraphs to the paragraphs of the page's plain text, in order. A paragraph the page
    /// shows differently (a header, say) is left out of the link rather than guessed at.
    fn build(doc: &Doc, page_text: &str) -> Link {
        let mut model: Vec<(String, &[Run])> = Vec::new();
        for block in &doc.blocks {
            if let Block::Paragraph { runs, .. } = block {
                let text: String = runs.iter().map(|r| if r.style.note { format!("[{}]", r.text) } else { r.text.clone() }).collect();
                model.push((text, runs));
            }
        }
        let mut link = Link::default();
        let mut next = 0;
        let mut at = 0;
        for line in page_text.split('\n') {
            let length = line.chars().count();
            if let Some(found) = model[next.min(model.len())..].iter().position(|(text, _)| text == line) {
                let (_, runs) = &model[next + found];
                let mut start = 0;
                let mut parts = Vec::new();
                for run in *runs {
                    let n = run_chars(run);
                    parts.push((start, n, run.src));
                    start += n;
                }
                link.paras.push(LinkPara { page_start: at, length, runs: parts });
                next += found + 1;
            }
            at += length + 1;
        }
        link
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.paras.is_empty()
    }

    /// The bytes behind a stretch of the page's plain text, as (first, one past the last).
    pub fn bytes_of(&self, from: usize, to: usize) -> Option<(usize, usize)> {
        let (from, to) = (from.min(to), from.max(to));
        let mut found: Option<(usize, usize)> = None;
        let mut take = |a: usize, b: usize| found = Some(found.map_or((a, b), |(x, y)| (x.min(a), y.max(b))));
        for para in &self.paras {
            let end = para.page_start + para.length;
            // A caret with nothing selected stands for the character after it.
            if end < from || para.page_start > to.max(from + 1) {
                continue;
            }
            for (start, n, src) in &para.runs {
                let Some((a, b)) = *src else { continue };
                let (rs, re) = (para.page_start + start, para.page_start + start + n);
                let (lo, hi) = (rs.max(from), re.min(to.max(from + 1)));
                if lo >= hi {
                    continue;
                }
                // Where each character is one byte, the selection narrows to its bytes; otherwise it's the whole run's.
                if b - a == *n { take(a + (lo - rs), a + (hi - rs)) } else { take(a, b) }
            }
        }
        found
    }

    /// The stretch of the page's plain text that comes from a range of bytes, as (first, one past the last).
    pub fn text_of(&self, from: usize, to: usize) -> Option<(usize, usize)> {
        let (from, to) = (from.min(to), from.max(to).max(from + 1));
        let mut found: Option<(usize, usize)> = None;
        let mut take = |a: usize, b: usize| found = Some(found.map_or((a, b), |(x, y)| (x.min(a), y.max(b))));
        for para in &self.paras {
            for (start, n, src) in &para.runs {
                let Some((a, b)) = *src else { continue };
                let (lo, hi) = (a.max(from), b.min(to));
                if lo >= hi {
                    continue;
                }
                let base = para.page_start + start;
                if b - a == *n { take(base + (lo - a), base + (hi - a)) } else { take(base, base + n) }
            }
        }
        found
    }
}

/// The model with a marker paragraph where each problem was met, for the page to show. The marker's words are the
/// note's number and its place; the note itself is in the list.
pub fn with_markers(doc: &Doc) -> Doc {
    let mut shown = doc.clone();
    let mut problems: Vec<(usize, usize, usize)> = doc.problems.iter().enumerate().map(|(n, p)| (p.block, n, p.at)).collect();
    problems.sort();
    for (inserted, (block, n, at)) in problems.into_iter().enumerate() {
        let text = if doc.problems[n].stopped { crate::i18n::tf!("[Note {}: decoding stopped here, at byte 0x{:X}]", n + 1, at) } else { crate::i18n::tf!("[Note {}: at byte 0x{:X}]", n + 1, at) };
        let marker = Block::Paragraph { runs: vec![Run { text, style: Style { bold: true, ..Style::default() }, src: None }], align: legacy_docs::Align::Left };
        let place = (block + inserted).min(shown.blocks.len());
        shown.blocks.insert(place, marker);
    }
    shown
}

/// A document on show.
pub struct LegacyPage {
    pub kind: Kind,
    pub probe: Option<Probe>,
    /// Whether the person chose the reader, so that the page says so.
    pub chosen: bool,
    /// The conversion, as it's saved.
    pub doc: Doc,
    /// The page's own text, which is the conversion's RTF with markers for the notes.
    pub buffer: TextBuffer,
    pub state: RtfState,
    pub hex: HexBuffer,
    pub hex_state: crate::views::ViewState,
    pub show_bytes: bool,
    pub show_notes: bool,
    pub link: Link,
    linked_for: Option<u64>,
    /// The two selections as last seen, so that a change in one is carried to the other once.
    seen_page: (usize, usize),
    seen_hex: (usize, usize),
}

impl LegacyPage {
    pub fn build(name: &str, bytes: &[u8], kind: Kind, probe: Option<Probe>, chosen: bool) -> Result<Self, String> {
        let (_, doc) = legacy_docs::batch::convert_file(name, bytes, Some(kind))?;
        let rtf = legacy_docs::to_rtf(&with_markers(&doc));
        let mut buffer = TextBuffer::default();
        buffer.set_content(rtf.split('\n').map(str::to_string).collect());
        buffer.read_only = true;
        let mut hex = HexBuffer::default();
        hex.load(bytes.to_vec());
        hex.read_only = true;
        Ok(Self { kind, probe, chosen, doc, buffer, state: RtfState::default(), hex, hex_state: Default::default(), show_bytes: false, show_notes: false, link: Link::default(), linked_for: None, seen_page: (0, 0), seen_hex: (0, 0) })
    }

    /// The one line above the page: the format, and how it came to be shown.
    pub fn title(&self) -> String {
        crate::i18n::tf!("{} document, shown converted", self.doc.format)
    }

    /// The reader's confidence and evidence, in words, or that the person chose the reader.
    pub fn basis(&self) -> String {
        match (&self.probe, self.chosen) {
            (_, true) => crate::i18n::tf!("Read as {} by choice", self.kind.name()),
            (Some(p), false) => crate::i18n::tf!("Confidence {}: {}", crate::i18n::tr(p.confidence.name()), p.evidence),
            (None, false) => String::new(),
        }
    }

    /// Works out the link once the page has been read from its text.
    fn ensure_link(&mut self) {
        self.state.ensure(&self.buffer);
        let version = self.buffer.version();
        if self.linked_for == Some(version) {
            return;
        }
        self.linked_for = Some(version);
        let Some(page) = self.state.doc.as_ref() else { return };
        let text = page.plain_text(0, page.chars.len());
        self.link = Link::build(&with_markers(&self.doc), &text);
    }

    /// The page's plain text up to a character of the file, counted in characters.
    fn plain_before(&self, flat: usize) -> usize {
        self.state.doc.as_ref().map_or(0, |d| d.plain_text(0, flat).chars().count())
    }

    /// The character of the file at which the page's plain text has had this many characters.
    fn flat_after(&self, plain: usize) -> usize {
        let Some(page) = self.state.doc.as_ref() else { return 0 };
        let (mut low, mut high) = (0, page.chars.len());
        while low < high {
            let middle = (low + high) / 2;
            if self.plain_before(middle) >= plain { high = middle } else { low = middle + 1 }
        }
        low
    }

    /// Carries a change of selection across, from the page to the bytes or the other way, once. Call after both
    /// have been drawn.
    pub fn follow_selections(&mut self) {
        if !self.show_bytes {
            return;
        }
        self.ensure_link();
        let page = self.state.selection(&self.buffer);
        let hex = (self.hex.anchor.min(self.hex.caret), self.hex.anchor.max(self.hex.caret));
        if page != self.seen_page {
            self.seen_page = page;
            let (a, b) = (self.plain_before(page.0), self.plain_before(page.1));
            if let Some((x, y)) = self.link.bytes_of(a, b) {
                self.hex.move_caret(y, false);
                self.hex.move_caret(x, true);
                self.hex.reveal = true;
            }
            self.seen_hex = (self.hex.anchor.min(self.hex.caret), self.hex.anchor.max(self.hex.caret));
        } else if hex != self.seen_hex {
            self.seen_hex = hex;
            if let Some((a, b)) = self.link.text_of(hex.0, hex.1) {
                let (from, to) = (self.flat_after(a), self.flat_after(b));
                visual_rtf_view::select_flat(&mut self.buffer, &self.state, from, to);
            }
            self.seen_page = self.state.selection(&self.buffer);
        }
    }

    /// Selects a stretch of the page's plain text, counted in characters, as a person's drag would.
    pub fn select_plain(&mut self, from: usize, to: usize) {
        self.state.ensure(&self.buffer);
        let (a, b) = (self.flat_after(from), self.flat_after(to));
        visual_rtf_view::select_flat(&mut self.buffer, &self.state, a, b);
    }

    /// Shows a byte of the file, selected, in the hex view beside the page.
    pub fn show_byte(&mut self, at: usize) {
        self.show_bytes = true;
        let at = at.min(self.hex.len().saturating_sub(1));
        self.hex.move_caret(at + 1, false);
        self.hex.move_caret(at, true);
        self.hex.reveal = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view_sample() -> Vec<u8> {
        legacy_docs::view_sample()
    }

    #[test]
    fn a_page_is_built_read_only_with_the_rtf_of_the_conversion_and_its_bytes_untouched() {
        let bytes = view_sample();
        let probe = legacy_docs::probe("LETTER", &bytes);
        let page = LegacyPage::build("LETTER", &bytes, Kind::AcornView, probe, false).unwrap();
        assert!(page.buffer.read_only && page.hex.read_only);
        assert_eq!(page.hex.bytes(), bytes, "the original bytes are what the hex view holds");
        assert_eq!(page.title(), "Acorn VIEW document, shown converted");
        assert!(page.basis().starts_with("Confidence high: "), "{}", page.basis());
        assert!(page.buffer.line(0).starts_with("{\\rtf1"));
    }

    #[test]
    fn selecting_text_gives_its_bytes_and_selecting_bytes_gives_its_text() {
        let bytes = view_sample();
        let mut page = LegacyPage::build("LETTER", &bytes, Kind::AcornView, None, true).unwrap();
        page.ensure_link();
        assert!(!page.link.is_empty());
        let page_text = page.state.doc.as_ref().unwrap().plain_text(0, page.state.doc.as_ref().unwrap().chars.len());
        let at = page_text.find("bold").unwrap();
        let chars = page_text[..at].chars().count();
        let (a, b) = page.link.bytes_of(chars, chars + 4).unwrap();
        assert_eq!(&bytes[a..b], b"bold");
        let (x, y) = page.link.text_of(a, b).unwrap();
        assert_eq!((x, y), (chars, chars + 4));
        // Through the buffers, as the windows do it.
        page.show_bytes = true;
        let (from, to) = (page.flat_after(chars), page.flat_after(chars + 4));
        visual_rtf_view::select_flat(&mut page.buffer, &page.state, from, to);
        page.follow_selections();
        assert_eq!((page.hex.anchor.min(page.hex.caret), page.hex.anchor.max(page.hex.caret)), (a, b));
        page.hex.move_caret(b + 5, false);
        page.hex.move_caret(b + 1, true);
        page.follow_selections();
        let (lo, hi) = page.state.selection(&page.buffer);
        assert_eq!(page.state.doc.as_ref().unwrap().plain_text(lo, hi), " and");
    }

    #[test]
    fn markers_show_where_a_note_is() {
        let bytes = view_sample();
        let page = LegacyPage::build("LETTER", &bytes, Kind::AcornView, None, true).unwrap();
        assert!(!page.doc.problems.is_empty());
        let shown = with_markers(&page.doc);
        assert_eq!(shown.blocks.len(), page.doc.blocks.len() + page.doc.problems.len());
        let rtf = legacy_docs::to_rtf(&shown);
        assert!(rtf.contains("Note 1: at byte 0x"), "{rtf}");
    }
}
