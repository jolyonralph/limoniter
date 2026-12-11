//! Compiling a manuscript: the chapters put together, in the order the outline has, as one DOCX, EPUB or PDF in either
//! standard manuscript format (Shunn's: double-spaced, a header with surname, title and page number, chapters a third
//! of the way down a new page) or as a book for reading. This file holds the choices, the reading of the chapters
//! into blocks and the little rules (the surname, the rounded word count); `manuscript_docx.rs`, `manuscript_epub.rs`
//! and `manuscript_pdf.rs` write the files. No window in here.

use crate::i18n::{tf, tr};
use crate::manuscript::{self, thousands};
use crate::manuscript_blocks::{self as blocks, Block};
use serde_json::{Value, json};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// Shunn's standard manuscript format, as agents and editors ask for it.
    Standard,
    /// For reading: a serif face, single-spaced, indented paragraphs.
    Book,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    Docx,
    Epub,
    Pdf,
}

impl Output {
    pub const ALL: [Output; 3] = [Output::Docx, Output::Epub, Output::Pdf];

    pub fn extension(self) -> &'static str {
        match self {
            Output::Docx => "docx",
            Output::Epub => "epub",
            Output::Pdf => "pdf",
        }
    }

    pub fn label(self) -> String {
        match self {
            Output::Docx => tr("Word (DOCX)"),
            Output::Epub => tr("EPUB 3"),
            Output::Pdf => tr("PDF"),
        }
        .to_string()
    }
}

/// The face of a standard manuscript (a book is always in a serif face).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Courier,
    Times,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paper {
    A4,
    Letter,
}

impl Paper {
    /// Width and height in points (72nds of an inch).
    pub fn points(self) -> (f32, f32) {
        match self {
            Paper::A4 => (595.28, 841.89),
            Paper::Letter => (612.0, 792.0),
        }
    }

    /// Width and height in twips (20ths of a point), as Word counts.
    pub fn twips(self) -> (u32, u32) {
        match self {
            Paper::A4 => (11906, 16838),
            Paper::Letter => (12240, 15840),
        }
    }
}

/// Everything the Compile box asks, kept for the book.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub format: Format,
    pub output: Output,
    pub face: Face,
    pub paper: Paper,
    pub title: String,
    /// The name as the writer is known, under the title.
    pub author: String,
    /// The short title in the header; empty means the title's first words.
    pub short_title: String,
    /// The address block at the top of the title page, a line to a row.
    pub contact: String,
    pub title_page: bool,
    pub the_end: bool,
    /// Chapters (by their path in the book) not to put in.
    pub left_out: Vec<String>,
    pub language: String,
}

impl Options {
    pub fn new(title: &str) -> Self {
        Options {
            format: Format::Standard,
            output: Output::Docx,
            face: Face::Courier,
            paper: Paper::A4,
            title: title.to_string(),
            author: String::new(),
            short_title: String::new(),
            contact: String::new(),
            title_page: true,
            the_end: true,
            left_out: Vec::new(),
            language: "en-GB".to_string(),
        }
    }

    /// What was last chosen for the book (the `compile` part of its order file), over the defaults.
    pub fn from_json(value: Option<&Value>, title: &str) -> Self {
        let mut o = Options::new(title);
        let Some(v) = value else { return o };
        let text = |key: &str| v.get(key).and_then(Value::as_str).map(str::to_string);
        match text("format").as_deref() {
            Some("book") => o.format = Format::Book,
            Some("standard") => o.format = Format::Standard,
            _ => {}
        }
        match text("output").as_deref() {
            Some("epub") => o.output = Output::Epub,
            Some("pdf") => o.output = Output::Pdf,
            Some("docx") => o.output = Output::Docx,
            _ => {}
        }
        match text("face").as_deref() {
            Some("times") => o.face = Face::Times,
            Some("courier") => o.face = Face::Courier,
            _ => {}
        }
        match text("paper").as_deref() {
            Some("letter") => o.paper = Paper::Letter,
            Some("a4") => o.paper = Paper::A4,
            _ => {}
        }
        if let Some(t) = text("title").filter(|t| !t.trim().is_empty()) {
            o.title = t;
        }
        o.author = text("author").unwrap_or_default();
        o.short_title = text("short_title").unwrap_or_default();
        o.contact = text("contact").unwrap_or_default();
        if let Some(b) = v.get("title_page").and_then(Value::as_bool) {
            o.title_page = b;
        }
        if let Some(b) = v.get("the_end").and_then(Value::as_bool) {
            o.the_end = b;
        }
        if let Some(Value::Array(list)) = v.get("left_out") {
            o.left_out = list.iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
        }
        if let Some(l) = text("language").filter(|l| !l.trim().is_empty()) {
            o.language = l;
        }
        o
    }

    pub fn to_json(&self) -> Value {
        json!({
            "format": if self.format == Format::Book { "book" } else { "standard" },
            "output": self.output.extension(),
            "face": if self.face == Face::Times { "times" } else { "courier" },
            "paper": if self.paper == Paper::Letter { "letter" } else { "a4" },
            "title": self.title,
            "author": self.author,
            "short_title": self.short_title,
            "contact": self.contact,
            "title_page": self.title_page,
            "the_end": self.the_end,
            "left_out": self.left_out,
            "language": self.language,
        })
    }

    /// The last word of the name, as the header has it ("Jane Q. Smith" is "Smith").
    pub fn surname(&self) -> String {
        self.author.split_whitespace().last().unwrap_or_default().to_string()
    }

    /// The words of the header between the surname and the page number: the short title, or the title's first three
    /// words, in capitals.
    pub fn header_title(&self) -> String {
        let source = if self.short_title.trim().is_empty() { self.title.split_whitespace().take(3).collect::<Vec<_>>().join(" ") } else { self.short_title.trim().to_string() };
        source.to_uppercase()
    }

    /// The header as a standard manuscript has it, up to the page number: "Smith / TITLE /".
    pub fn header_text(&self) -> String {
        let mut parts = Vec::new();
        for part in [self.surname(), self.header_title()] {
            if !part.is_empty() {
                parts.push(part);
            }
        }
        parts.push(String::new());
        parts.join(" / ").trim_end().to_string() + " "
    }

    /// The contact block's rows: what's been written, or else just the name.
    pub fn contact_lines(&self) -> Vec<String> {
        let lines: Vec<String> = self.contact.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
        if lines.is_empty() && !self.author.trim().is_empty() { vec![self.author.trim().to_string()] } else { lines }
    }

    /// How the pages are set, for each writer to follow.
    pub fn style(&self) -> Style {
        match self.format {
            Format::Standard => {
                let serif = self.face == Face::Times;
                Style { serif, font_name: if serif { "Times New Roman" } else { "Courier New" }, css_family: if serif { "\"Times New Roman\", Times, serif" } else { "\"Courier New\", Courier, monospace" }, size: 12.0, spacing: 2.0, indent: 0.5, justify: false, break_mark: "#", first_unindented: false }
            }
            Format::Book => Style { serif: true, font_name: "Times New Roman", css_family: "Georgia, \"Times New Roman\", Times, serif", size: 11.0, spacing: 1.15, indent: 0.25, justify: true, break_mark: "* * *", first_unindented: true },
        }
    }
}

impl Style {
    /// The distance from one line to the next, in points. A standard manuscript's is exactly double the type size, as
    /// a typewriter's was; a book's is the face's own line height (about 1.15 times its size) times `spacing`.
    pub fn line_points(&self) -> f32 {
        if self.spacing >= 2.0 { self.size * self.spacing } else { self.size * 1.15 * self.spacing }
    }

    /// The line spacing as Word's attributes have it: exact for double, else a multiple of the face's own.
    pub fn word_line(&self) -> String {
        if self.spacing >= 2.0 { format!("w:line=\"{}\" w:lineRule=\"exact\"", (self.line_points() * 20.0).round() as i32) } else { format!("w:line=\"{}\" w:lineRule=\"auto\"", (self.spacing * 240.0).round() as i32) }
    }
}

/// How a format sets its pages.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub serif: bool,
    pub font_name: &'static str,
    pub css_family: &'static str,
    /// Points.
    pub size: f32,
    /// Line spacing as a multiple of single: 2 is double.
    pub spacing: f32,
    /// First-line indent, inches.
    pub indent: f32,
    pub justify: bool,
    pub break_mark: &'static str,
    /// The first paragraph after a heading or a scene break isn't indented, as in printed books.
    pub first_unindented: bool,
}

/// A chapter's words and blocks, ready for the writers.
pub struct Chapter {
    pub title: String,
    pub blocks: Vec<Block>,
    pub words: usize,
}

pub struct Cover {
    pub extension: &'static str,
    pub bytes: Vec<u8>,
}

pub struct Compiled {
    pub options: Options,
    pub chapters: Vec<Chapter>,
    pub words: usize,
    pub cover: Option<Cover>,
}

/// A chapter as it was read: its path in the book, its name if it has no heading, and its lines.
pub struct Source {
    pub rel: String,
    pub fallback_title: String,
    pub lines: Vec<String>,
}

impl Compiled {
    /// The chapters not left out, read into blocks.
    pub fn build(options: &Options, sources: &[Source]) -> Compiled {
        let mut chapters = Vec::new();
        for source in sources.iter().filter(|s| !options.left_out.contains(&s.rel)) {
            let printable = manuscript::printable(&source.lines);
            let title = if printable.title.is_empty() { source.fallback_title.clone() } else { printable.title };
            chapters.push(Chapter { title, blocks: blocks::chapter_blocks(&printable.lines), words: printable.words });
        }
        let words = chapters.iter().map(|c| c.words).sum();
        Compiled { options: options.clone(), chapters, words, cover: None }
    }

    /// The title page's word count as agents expect it.
    pub fn words_text(&self) -> String {
        tf!("about {} words", thousands(rounded_words(self.words) as i64))
    }

    /// The file's bytes in the output chosen.
    pub fn write(&self) -> Result<Vec<u8>, String> {
        if self.chapters.is_empty() {
            return Err(tr("There are no chapters to put in. Tick at least one.").to_string());
        }
        match self.options.output {
            Output::Docx => Ok(crate::manuscript_docx::write(self)),
            Output::Epub => Ok(crate::manuscript_epub::write(self)),
            Output::Pdf => Ok(crate::manuscript_pdf::write(self)),
        }
    }

    pub fn the_end(&self) -> String {
        tr("THE END").to_string()
    }

    pub fn by_line(&self) -> String {
        if self.options.author.trim().is_empty() { String::new() } else { tf!("by {}", self.options.author.trim()) }
    }
}

/// A word count as it's written on a manuscript: to the nearest hundred under ten thousand and to the nearest
/// thousand above (an 82,340-word novel is "about 82,000 words").
pub fn rounded_words(n: usize) -> usize {
    match n {
        0..100 => n,
        100..10_000 => (n + 50) / 100 * 100,
        _ => (n + 500) / 1000 * 1000,
    }
}

/// A cover picture in the book's folder (`cover.jpg`, `cover.jpeg` or `cover.png`, in any case), for an EPUB.
pub fn find_cover(root: &Path) -> Option<Cover> {
    for entry in std::fs::read_dir(root).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let extension = match name.as_str() {
            "cover.jpg" | "cover.jpeg" => "jpg",
            "cover.png" => "png",
            _ => continue,
        };
        if let Ok(bytes) = std::fs::read(entry.path()) {
            return Some(Cover { extension, bytes });
        }
    }
    None
}

/// A name for the file: the title with nothing in it a file name can't have.
pub fn file_name(title: &str, output: Output) -> String {
    let stem = manuscript::file_stem(title);
    format!("{}.{}", if stem.is_empty() { "manuscript".to_string() } else { stem }, output.extension())
}

/// Text safe to put in XML: the characters XML doesn't allow are taken out, and the four it reserves are written as
/// entities.
pub fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
pub(crate) fn sample_sources() -> Vec<Source> {
    let lines = |t: &str| t.lines().map(str::to_string).collect::<Vec<_>>();
    vec![
        Source { rel: "Chapters/01.md".into(), fallback_title: "01".into(), lines: lines("# The Lighthouse\n<!-- synopsis: arrival -->\n\nMara came by *boat* & rain. \"Hello,\" she said.\n\nNobody **answered**.\n\n* * *\n\nLater, the lamp.\n\n> A quoted line.\n\n- one\n- two") },
        Source { rel: "Chapters/02.md".into(), fallback_title: "02".into(), lines: lines("# Tide <Table>\n\nMorning came.\n\n#\n\nThe end of the day.") },
        Source { rel: "Chapters/03.md".into(), fallback_title: "03".into(), lines: lines("Untitled chapter text.") },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_counts_round_as_agents_expect() {
        assert_eq!(rounded_words(57), 57);
        assert_eq!(rounded_words(1_249), 1_200);
        assert_eq!(rounded_words(1_250), 1_300);
        assert_eq!(rounded_words(9_960), 10_000);
        assert_eq!(rounded_words(82_340), 82_000);
        assert_eq!(rounded_words(82_500), 83_000);
        assert_eq!(rounded_words(0), 0);
    }

    #[test]
    fn the_header_is_surname_short_title_and_page() {
        let mut o = Options::new("The Long Lighthouse Keeper");
        o.author = "Jane Q. Smith".into();
        assert_eq!(o.header_text(), "Smith / THE LONG LIGHTHOUSE / ");
        o.short_title = "Keeper".into();
        assert_eq!(o.header_text(), "Smith / KEEPER / ");
        o.author.clear();
        assert_eq!(o.header_text(), "KEEPER / ");
    }

    #[test]
    fn standard_is_double_spaced_with_a_half_inch_indent_and_a_book_is_single() {
        let mut o = Options::new("T");
        let s = o.style();
        assert!((s.spacing - 2.0).abs() < f32::EPSILON && (s.size - 12.0).abs() < f32::EPSILON && !s.serif && s.break_mark == "#");
        o.face = Face::Times;
        assert!(o.style().serif);
        o.format = Format::Book;
        let b = o.style();
        assert!(b.spacing < 1.5 && b.serif && b.first_unindented && b.break_mark == "* * *");
    }

    #[test]
    fn choices_survive_the_order_file() {
        let mut o = Options::new("Book");
        o.format = Format::Book;
        o.output = Output::Epub;
        o.paper = Paper::Letter;
        o.author = "A. Writer".into();
        o.contact = "1 High St\nTown".into();
        o.the_end = false;
        o.left_out = vec!["Chapters/02.md".into()];
        let back = Options::from_json(Some(&o.to_json()), "Other");
        assert_eq!(back, o);
        assert_eq!(Options::from_json(None, "Other").title, "Other");
    }

    #[test]
    fn leaving_a_chapter_out_leaves_it_out_of_the_words() {
        let mut o = Options::new("T");
        let all = Compiled::build(&o, &sample_sources());
        assert_eq!(all.chapters.len(), 3);
        assert_eq!(all.chapters[0].title, "The Lighthouse");
        assert_eq!(all.chapters[2].title, "03");
        o.left_out.push("Chapters/02.md".into());
        let some = Compiled::build(&o, &sample_sources());
        assert_eq!(some.chapters.len(), 2);
        assert!(some.words < all.words);
        assert_eq!(all.words, all.chapters.iter().map(|c| c.words).sum::<usize>());
    }

    #[test]
    fn xml_escape_keeps_documents_well_formed() {
        assert_eq!(xml_escape("a & b <c> \"d\"\u{1}"), "a &amp; b &lt;c&gt; &quot;d&quot;");
    }
}

#[cfg(test)]
#[path = "manuscript_compile_tests.rs"]
mod written_tests;
