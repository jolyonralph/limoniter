//! A compiled manuscript as a PDF, set with Limoniter's own PDF writer: Courier or Times (which every PDF reader has),
//! a title page, each chapter on a new page a third of the way down, and the header (or the page number below) on every
//! page after the title page, with a bookmark for each chapter. Text goes in the Windows-1252 set the standard fonts
//! are read in, so a character outside it shows as a question mark.

use crate::manuscript_blocks::{Block, Run};
use crate::manuscript_compile::{Compiled, Format, Style};
use crate::pdf::{Bookmark, Document, Font, Page, Rgb, text_width};

const MARGIN: f32 = 72.0;
/// How far in a block quote and a list sit, points.
const QUOTE_INDENT: f32 = 36.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Align {
    Left,
    Justify,
    Centre,
}

/// A piece of a word: some text in one font. Only the last piece of a word ends in a space.
struct Atom {
    text: String,
    font: Font,
}

struct Typesetter<'a> {
    compiled: &'a Compiled,
    style: Style,
    document: Document,
    page: Page,
    /// Where the next line starts, down from the top of the page.
    y: f32,
    /// The number the next numbered page gets.
    number: usize,
    /// The page being set is numbered (the title page isn't).
    numbered: bool,
    width: f32,
    height: f32,
}

impl<'a> Typesetter<'a> {
    fn new(compiled: &'a Compiled) -> Self {
        let (width, height) = compiled.options.paper.points();
        let mut document = Document::a4(&compiled.options.title);
        document.width = width;
        document.height = height;
        Typesetter { compiled, style: compiled.options.style(), document, page: Page::default(), y: MARGIN, number: 1, numbered: false, width, height }
    }

    fn font(&self, bold: bool, italic: bool) -> Font {
        if self.style.serif { Font::serif(bold, italic) } else { Font::courier(bold, italic) }
    }

    fn bottom(&self) -> f32 {
        self.height - MARGIN
    }

    /// Ends the page being set and begins another.
    fn new_page(&mut self, numbered: bool) {
        let done = std::mem::take(&mut self.page);
        if !done.is_empty() || !self.document.pages.is_empty() || self.y > MARGIN {
            self.document.pages.push(done);
        }
        self.numbered = numbered;
        self.y = MARGIN;
        if numbered {
            self.page_furniture();
            self.number += 1;
        }
    }

    /// The header of a standard manuscript ("Smith / TITLE / 12", at the right, half an inch down) or a book's page
    /// number (at the foot, in the middle).
    fn page_furniture(&mut self) {
        let size = self.style.size;
        let font = self.font(false, false);
        match self.compiled.options.format {
            Format::Standard => {
                let text = format!("{}{}", self.compiled.options.header_text(), self.number);
                let x = self.width - MARGIN - text_width(&text, font, size);
                self.page.text(&self.document, x, 36.0 + size * 0.8, font, size, Rgb::BLACK, &text);
            }
            Format::Book => {
                let text = self.number.to_string();
                let x = (self.width - text_width(&text, font, size)) / 2.0;
                self.page.text(&self.document, x, self.height - 36.0 - size * 0.2, font, size, Rgb::BLACK, &text);
            }
        }
    }

    /// Makes room for a line, going to a new page if it won't fit.
    fn room(&mut self, lh: f32) {
        if self.y + lh > self.bottom() + 0.5 {
            self.new_page(self.numbered);
        }
    }

    /// Cuts runs into words, each a few atoms, breaking any word wider than a line.
    fn words(&self, runs: &[Run], size: f32, avail: f32, bold_all: bool) -> Vec<Vec<Atom>> {
        let mut words: Vec<Vec<Atom>> = Vec::new();
        let mut open = false;
        for run in runs {
            if run.is_break() {
                words.push(vec![Atom { text: "\n".into(), font: Font::Mono }]);
                open = false;
                continue;
            }
            let font = self.font(run.bold || bold_all, run.italic);
            for piece in run.text.split_inclusive(' ') {
                if piece.trim().is_empty() {
                    // A space on its own closes the word before it.
                    if let Some(last) = words.last_mut().filter(|_| open)
                        && let Some(atom) = last.last_mut()
                    {
                        atom.text.push(' ');
                    }
                    open = false;
                    continue;
                }
                let mut text = piece.to_string();
                // A word wider than the line is cut where it fills it.
                while text_width(text.trim_end(), font, size) > avail && text.chars().count() > 1 {
                    let mut cut = 0;
                    for (n, ch) in text.char_indices() {
                        if text_width(&text[..n + ch.len_utf8()], font, size) > avail {
                            break;
                        }
                        cut = n + ch.len_utf8();
                    }
                    let cut = cut.max(text.chars().next().map_or(1, char::len_utf8));
                    let head: String = text.drain(..cut).collect();
                    if open {
                        words.last_mut().unwrap().push(Atom { text: head, font });
                    } else {
                        words.push(vec![Atom { text: head, font }]);
                    }
                    open = false;
                }
                let closes = text.ends_with(' ');
                if open {
                    words.last_mut().unwrap().push(Atom { text, font });
                } else {
                    words.push(vec![Atom { text, font }]);
                }
                open = !closes;
            }
        }
        words
    }

    /// Sets a paragraph, a line at a time.
    #[allow(clippy::too_many_arguments, reason = "a paragraph's whole shape is its arguments")]
    fn paragraph(&mut self, runs: &[Run], left: f32, right: f32, first_indent: f32, align: Align, size: f32, lh: f32, bold: bool, marker: Option<&str>) {
        let avail_full = self.width - left - right;
        let words = self.words(runs, size, avail_full - first_indent.max(0.0), bold);
        let space = |atoms: &[Atom]| atoms.last().map_or(0.0, |a| text_width(" ", a.font, size));
        let word_width = |atoms: &[Atom]| atoms.iter().map(|a| text_width(a.text.trim_end(), a.font, size)).sum::<f32>();
        let mut index = 0;
        let mut first = true;
        let mut marker = marker;
        while index < words.len() {
            let indent = if first { first_indent } else { 0.0 };
            let avail = avail_full - indent;
            let mut line: Vec<&Vec<Atom>> = Vec::new();
            let mut natural = 0.0;
            let mut forced = false;
            while index < words.len() {
                let word = &words[index];
                if word.len() == 1 && word[0].text == "\n" {
                    index += 1;
                    forced = true;
                    break;
                }
                let w = word_width(word);
                let add = if line.is_empty() { w } else { space(line[line.len() - 1]) + w };
                if !line.is_empty() && natural + add > avail + 0.01 {
                    break;
                }
                natural += add;
                line.push(word);
                index += 1;
            }
            let last = index >= words.len() || forced;
            self.room(lh);
            let baseline = self.y + lh / 2.0 + size * 0.3;
            if let Some(m) = marker.take() {
                let font = self.font(false, false);
                self.page.text(&self.document, MARGIN + 8.0, baseline, font, size, Rgb::BLACK, m);
            }
            let gaps = line.len().saturating_sub(1);
            let extra = if align == Align::Justify && !last && gaps > 0 { (avail - natural) / gaps as f32 } else { 0.0 };
            let mut x = left + indent + if align == Align::Centre { (avail - natural) / 2.0 } else { 0.0 };
            // Lines that aren't stretched go out as one piece of text for each run of one font, which is also how a
            // reader copies them; justified lines are placed a word at a time.
            let mut piece: Option<(f32, Font, String)> = None;
            let put = |t: &mut Self, piece: &mut Option<(f32, Font, String)>| {
                if let Some((px, font, text)) = piece.take() {
                    let text = text.trim_end();
                    if !text.is_empty() {
                        t.page.text(&t.document, px, baseline, font, size, Rgb::BLACK, text);
                    }
                }
            };
            for (n, word) in line.iter().enumerate() {
                for atom in word.iter() {
                    let text = atom.text.trim_end();
                    match &mut piece {
                        Some((_, font, buffer)) if *font == atom.font => buffer.push_str(text),
                        _ => {
                            put(self, &mut piece);
                            piece = Some((x, atom.font, text.to_string()));
                        }
                    }
                    x += text_width(text, atom.font, size);
                }
                if n < gaps {
                    let gap = space(word);
                    if extra > 0.0 {
                        put(self, &mut piece);
                    } else if let Some((_, _, buffer)) = &mut piece {
                        buffer.push(' ');
                    }
                    x += gap + extra;
                }
            }
            put(self, &mut piece);
            self.y += lh;
            first = false;
        }
    }

    fn plain_line(&mut self, text: &str, size: f32, lh: f32, bold: bool, align: Align) {
        let run = Run { text: text.to_string(), bold, italic: false };
        self.paragraph(&[run], MARGIN, MARGIN, 0.0, align, size, lh, false, None);
    }

    fn title_page(&mut self) {
        let o = &self.compiled.options;
        let (size, lh) = (self.style.size, self.style.line_points());
        self.new_page(false);
        match o.format {
            Format::Standard => {
                let single = size * 1.2;
                let count = self.compiled.words_text();
                let font = self.font(false, false);
                let contact = o.contact_lines();
                let x = self.width - MARGIN - text_width(&count, font, size);
                self.page.text(&self.document, x, self.y + size * 0.8, font, size, Rgb::BLACK, &count);
                for line in &contact {
                    self.plain_line(line, size, single, false, Align::Left);
                }
                self.y = (self.height / 2.0 - lh).max(self.y + lh);
                let title = o.title.clone();
                self.plain_line(&title, size, lh, false, Align::Centre);
                let by = self.compiled.by_line();
                if !by.is_empty() {
                    self.plain_line(&by, size, lh, false, Align::Centre);
                }
            }
            Format::Book => {
                self.y = self.height / 3.0;
                let title = o.title.clone();
                self.plain_line(&title, 28.0, 36.0, true, Align::Centre);
                self.y += 14.0;
                let by = self.compiled.by_line();
                if !by.is_empty() {
                    self.plain_line(&by, 14.0, 20.0, false, Align::Centre);
                }
            }
        }
    }

    fn chapter(&mut self, index: usize) {
        let c = self.compiled;
        let chapter = &c.chapters[index];
        let (size, lh) = (self.style.size, self.style.line_points());
        self.new_page(true);
        self.y = self.height / 3.0;
        self.document.bookmarks.push(Bookmark { depth: 0, title: chapter.title.clone(), page: self.document.pages.len(), y: self.y });
        match c.options.format {
            Format::Standard => self.plain_line(&chapter.title, size, lh, false, Align::Centre),
            Format::Book => self.plain_line(&chapter.title, 18.0, 24.0, true, Align::Centre),
        }
        self.y += if c.options.format == Format::Standard { lh } else { 18.0 };
        let mut fresh = true;
        for block in &chapter.blocks {
            match block {
                Block::Para(runs) => {
                    let indent = if fresh && self.style.first_unindented { 0.0 } else { self.style.indent * 72.0 };
                    let align = if self.style.justify { Align::Justify } else { Align::Left };
                    self.paragraph(runs, MARGIN, MARGIN, indent, align, size, lh, false, None);
                    fresh = false;
                }
                Block::Quote(runs) => {
                    let align = if self.style.justify { Align::Justify } else { Align::Left };
                    self.paragraph(runs, MARGIN + QUOTE_INDENT, MARGIN + QUOTE_INDENT, 0.0, align, size, lh, false, None);
                    fresh = false;
                }
                Block::Item { marker, runs, .. } => {
                    self.paragraph(runs, MARGIN + QUOTE_INDENT, MARGIN, 0.0, Align::Left, size, lh, false, Some(marker));
                    fresh = false;
                }
                Block::Break => {
                    if self.style.first_unindented {
                        self.y += lh / 2.0;
                    }
                    self.plain_line(self.style.break_mark, size, lh, false, Align::Centre);
                    if self.style.first_unindented {
                        self.y += lh / 2.0;
                    }
                    fresh = true;
                }
            }
        }
        if c.options.the_end && index + 1 == c.chapters.len() {
            self.y += lh;
            self.room(lh * 2.0);
            let end = c.the_end();
            self.plain_line(&end, size, lh, false, Align::Centre);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        let done = std::mem::take(&mut self.page);
        self.document.pages.push(done);
        self.document.to_bytes()
    }
}

pub fn write(c: &Compiled) -> Vec<u8> {
    let mut t = Typesetter::new(c);
    if c.options.title_page {
        t.title_page();
    }
    for index in 0..c.chapters.len() {
        t.chapter(index);
    }
    t.finish()
}
