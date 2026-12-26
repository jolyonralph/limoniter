//! Documents from old word processors, converted to plain text, Markdown or RTF. Each format has a reader that turns
//! its file into a small model of paragraphs of styled text, page breaks, and headers and footers; the writers here
//! turn that model into the three outputs. What a format holds that the model can't (printer codes, fonts, margins)
//! is listed in the document's notes rather than dropped without a word.

mod amigaguide;
mod firstword;
mod pipedream;
mod ftxt;
mod prowrite;
mod protext;
mod finalwriter;
mod signum;
mod wordperfect;
mod wordworth;
pub(crate) mod wordstar;
pub(crate) mod acorn_view;
pub(crate) mod speedscript;
pub(crate) mod windows_write;
pub(crate) mod quill;
pub(crate) mod locoscript;
pub(crate) mod tasword;
pub(crate) mod appleworks;
pub(crate) mod awgs;
pub(crate) mod atariwriter;
pub mod batch;
// The harder old word processors (batch docs24d).
mod geowrite;
mod macwrite;
mod ms_works;
mod psion_word;
mod word_dos;
pub(crate) mod word_ole;
pub(crate) mod word_win;

/// How a stretch of text looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub superscript: bool,
    pub subscript: bool,
    /// A link to the heading with this number, counting from the document's first.
    pub link: Option<u16>,
    /// A footnote's mark, the run's text being its label.
    pub note: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub style: Style,
    /// The bytes of the original file this text was read from, as (first, one past the last), where the reader
    /// knows them. It's what links a selection on the page to the bytes beside it.
    pub src: Option<(usize, usize)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Centre,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// A paragraph: a line ended by a hard return. An empty one is a blank line.
    Paragraph { runs: Vec<Run>, align: Align },
    PageBreak,
    Header(String),
    Footer(String),
    /// A heading, level 1 the highest.
    Heading { level: u8, text: String },
    /// A footnote or endnote, kept at the end of the document; its mark is a run styled as a note.
    Footnote { label: String, text: String },
    /// A spreadsheet's cells: the first row its columns' names, the rest its rows.
    Table(Vec<Vec<String>>),
}

/// A converted document: what it was, its blocks, and what couldn't be carried over.
#[derive(Clone, Debug, Default)]
pub struct Doc {
    pub format: String,
    pub blocks: Vec<Block>,
    pub notes: Vec<String>,
    /// Where decoding stopped or something was skipped, each with its place in the file and in the blocks, for a
    /// marker in the page. Each is also in `notes`, with its byte offset.
    pub problems: Vec<Problem>,
}

/// Something a reader skipped or stopped at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The byte of the file it happened at.
    pub at: usize,
    /// How many blocks had been made when it happened: the marker goes before the block with this number.
    pub block: usize,
    pub text: String,
    /// Whether the reader gave up here, so that nothing after it is shown.
    pub stopped: bool,
}

impl Doc {
    /// Adds a problem, and its note with the byte offset in it.
    pub fn problem(&mut self, at: usize, block: usize, text: String, stopped: bool) {
        self.notes.push(crate::i18n::tf!("At byte 0x{:X}: {}", at, text));
        self.problems.push(Problem { at, block, text, stopped });
    }
}

/// A document format a reader here knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// WordStar 3 to 7, and HP's MemoMaker, which saves in WordStar's format.
    WordStar,
    /// Commodore's IFF formatted text (FTXT), from the Amiga's clipboard, NotePad and others.
    Ftxt,
    /// IFF WORD documents: ProWrite and New Horizons' other word processors.
    ProWrite,
    AmigaGuide,
    /// Arnor's Protext, on the Amiga, Atari ST, PC and CPC.
    Protext,
    /// GST's 1st Word and 1st Word Plus, on the Atari ST and the Archimedes.
    FirstWord,
    /// WordPerfect 4 and 5, on DOS, the Amiga and the Atari ST.
    WordPerfect,
    /// Signum! 1 and 2, on the Atari ST.
    Signum,
    /// Final Writer, on the Amiga.
    FinalWriter,
    /// Wordworth, on the Amiga.
    Wordworth,
    /// PipeDream, the Cambridge Z88's word processor and spreadsheet.
    PipeDream,
    /// Acorn's VIEW, on the BBC Micro and the Electron.
    AcornView,
    /// SpeedScript, the Commodore 64's type-in word processor.
    SpeedScript,
    /// Windows Write (.WRI), Windows 1 to 3.11.
    WindowsWrite,
    /// Psion's Quill, on the Sinclair QL (and its Thor, OPD and PC versions).
    Quill,
    /// LocoScript 1 to 4, on the Amstrad PCW.
    LocoScript,
    /// Tasword Two (and its text files kept as Tasword Three keeps them, if they are the same), on the ZX Spectrum.
    Tasword,
    /// geoWrite 2 on GEOS (Commodore 64, 128 and Plus/4), as the CVT form of its VLIR file.
    GeoWrite,
    /// Psion Word on the EPOC32 machines (Series 5 and its family).
    PsionWord,
    /// Microsoft Works for DOS, word processor files.
    MsWorks,
    /// Microsoft Word for DOS 1 to 5.5.
    WordDos,
    /// Word 1.x and 2.x for Windows (.DOC files starting DB A5).
    WordWin,
    /// Word 6, 95 and 97 to 2003 (.DOC compound files).
    WordOle,
    /// MacWrite 4.5 to 5.01.
    MacWrite,
    /// AtariWriter and AtariWriter Plus, on the Atari 8-bit computers.
    AtariWriter,
    /// AppleWorks (classic) word processor files, on the Apple II.
    AppleWorks,
    /// AppleWorks GS word processor files, on the Apple IIgs.
    AppleWorksGs,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::WordStar => "WordStar",
            Kind::Ftxt => "IFF FTXT",
            Kind::ProWrite => "ProWrite",
            Kind::AmigaGuide => "AmigaGuide",
            Kind::Protext => "Protext",
            Kind::FirstWord => "1st Word",
            Kind::WordPerfect => "WordPerfect",
            Kind::Signum => "Signum!",
            Kind::FinalWriter => "Final Writer",
            Kind::Wordworth => "Wordworth",
            Kind::PipeDream => "PipeDream",
            Kind::AcornView => "Acorn VIEW",
            Kind::SpeedScript => "SpeedScript",
            Kind::WindowsWrite => "Windows Write",
            Kind::Quill => "Quill",
            Kind::LocoScript => "LocoScript",
            Kind::Tasword => "Tasword",
            Kind::GeoWrite => "geoWrite",
            Kind::PsionWord => "Psion Word",
            Kind::MsWorks => "Microsoft Works (DOS)",
            Kind::WordDos => "Word for DOS",
            Kind::WordWin => "Word for Windows 1 and 2",
            Kind::WordOle => "Word 6 to 2003",
            Kind::MacWrite => "MacWrite",
            Kind::AtariWriter => "AtariWriter",
            Kind::AppleWorks => "AppleWorks",
            Kind::AppleWorksGs => "AppleWorks GS",
        }
    }
}

/// How sure a reader is that a file is its format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Confidence {
    /// Only habits of the bytes say so, and plain text may share them.
    Low,
    /// The bytes fit the format and little else, but the format has no mark of its own.
    Medium,
    /// The format's own mark is there, or the bytes fit so closely that nothing else would.
    High,
}

impl Confidence {
    pub fn name(self) -> &'static str {
        match self {
            Confidence::Low => "low",
            Confidence::Medium => "medium",
            Confidence::High => "high",
        }
    }
}

/// What a reader makes of a file's bytes: the format, how sure it is and why, in a few words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Probe {
    pub kind: Kind,
    pub confidence: Confidence,
    /// The evidence, in words, as shown to the person.
    pub evidence: String,
}

fn found(kind: Kind, confidence: Confidence, evidence: String) -> Option<Probe> {
    Some(Probe { kind, confidence, evidence })
}

/// Every reader asked in turn what it makes of the bytes; the one that's surest wins, the earlier one on a tie.
pub fn probe(name: &str, bytes: &[u8]) -> Option<Probe> {
    use crate::i18n::tr;
    let mut best: Option<Probe> = None;
    let mut offer = |candidate: Option<Probe>| {
        if let Some(c) = candidate
            && best.as_ref().is_none_or(|b| c.confidence > b.confidence)
        {
            best = Some(c);
        }
    };
    let lower = name.to_lowercase();
    match ftxt::form_type(bytes) {
        Some(b"FTXT") => offer(found(Kind::Ftxt, Confidence::High, tr("an IFF form of type FTXT").into())),
        Some(b"WORD") => offer(found(Kind::ProWrite, Confidence::High, tr("an IFF form of type WORD").into())),
        _ => {}
    }
    if amigaguide::looks_like(name, bytes) {
        let head = bytes[..bytes.len().min(4096)].iter().position(|c| !c.is_ascii_whitespace()).is_some_and(|i| bytes[i..].len() >= 9 && bytes[i..i + 9].eq_ignore_ascii_case(b"@database"));
        offer(if head { found(Kind::AmigaGuide, Confidence::High, tr("starts with @database").into()) } else { found(Kind::AmigaGuide, Confidence::Medium, tr("named .guide, with @node lines").into()) });
    }
    if firstword::looks_like(bytes) {
        offer(found(Kind::FirstWord, Confidence::High, tr("a layout line, then a ruler, near the start").into()));
    }
    if protext::looks_like(bytes) {
        offer(found(Kind::Protext, Confidence::Medium, tr("soft line ends and Protext's own codes in text").into()));
    }
    if pipedream::looks_like(bytes) {
        offer(found(Kind::PipeDream, Confidence::High, tr("starts with PipeDream's %OP% or %CO: line").into()));
    }
    if signum::looks_like(bytes) {
        offer(found(Kind::Signum, Confidence::High, tr("starts with sdoc and a version").into()));
    }
    if finalwriter::looks_like(bytes) {
        offer(found(Kind::FinalWriter, Confidence::High, tr("an IFF form of type SWRT").into()));
    }
    if wordworth::looks_like(bytes) {
        offer(found(Kind::Wordworth, Confidence::High, tr("an IFF form of type WOWO").into()));
    }
    if wordperfect::looks_like(bytes) {
        offer(if bytes.starts_with(b"\xFFWPC") {
            found(Kind::WordPerfect, Confidence::High, tr("starts with WordPerfect 5's header").into())
        } else if bytes.starts_with(&[0xFE, 0xFF, 0x61, 0x61]) {
            found(Kind::WordPerfect, Confidence::High, tr("a locked WordPerfect 4 file's mark").into())
        } else {
            found(Kind::WordPerfect, Confidence::Medium, tr("text whose codes are all WordPerfect 4's, closed as they should be").into())
        });
    }
    if let Some((confidence, why)) = acorn_view::probe(bytes) {
        offer(found(Kind::AcornView, confidence, why));
    }
    if let Some((confidence, why)) = wordstar::probe(bytes) {
        offer(found(Kind::WordStar, confidence, why));
    }
    if let Some((confidence, why)) = speedscript::probe(&lower, bytes) {
        offer(found(Kind::SpeedScript, confidence, why));
    }
    // Asked before Windows Write: the two share a header, and a tie (offset 96 left 0, which Write always fills)
    // is Word for DOS's.
    for (kind, found_by) in [
        (Kind::GeoWrite, geowrite::probe(bytes)),
        (Kind::PsionWord, psion_word::probe(bytes)),
        (Kind::MacWrite, macwrite::probe(bytes)),
        (Kind::MsWorks, ms_works::probe(bytes)),
        (Kind::WordDos, word_dos::probe(bytes)),
        (Kind::WordWin, word_win::probe(bytes)),
        (Kind::WordOle, word_ole::probe(bytes)),
    ] {
        if let Some((confidence, why)) = found_by {
            offer(found(kind, confidence, why));
        }
    }
    if let Some((confidence, why)) = windows_write::probe(bytes) {
        offer(found(Kind::WindowsWrite, confidence, why));
    }
    if let Some((confidence, why)) = quill::probe(bytes) {
        offer(found(Kind::Quill, confidence, why));
    }
    if let Some((confidence, why)) = locoscript::probe(bytes) {
        offer(found(Kind::LocoScript, confidence, why));
    }
    if let Some((confidence, why)) = tasword::probe(&lower, bytes) {
        offer(found(Kind::Tasword, confidence, why));
    }
    if let Some((confidence, why)) = atariwriter::probe(bytes) {
        offer(found(Kind::AtariWriter, confidence, why));
    }
    if let Some((confidence, why)) = appleworks::probe(&lower, bytes) {
        offer(found(Kind::AppleWorks, confidence, why));
    }
    if let Some((confidence, why)) = awgs::probe(&lower, bytes) {
        offer(found(Kind::AppleWorksGs, confidence, why));
    }
    best
}

/// Which format a file is in, if it's one of these, whatever the reader's confidence: by its bytes, as old word
/// processors' files seldom have endings that say.
pub fn detect(name: &str, bytes: &[u8]) -> Option<Kind> {
    probe(name, bytes).map(|p| p.kind)
}

/// The most of a file read as an old word processor's document when it's opened by itself.
pub const MOST_OPENED_BYTES: usize = 4 * 1024 * 1024;
/// The most of a compound file (Word 6 to 2003), whose pictures can make it far bigger than its words.
const MOST_COMPOUND_BYTES: usize = 64 * 1024 * 1024;

/// What a file opened by itself is taken for. WordStar and Protext are told apart from other text only by their
/// bytes' habits, so a file that's valid UTF-8 is taken for text rather than either; and so is any file whose reader
/// is no more than guessing and whose bytes are text in a character set Limoniter knows.
pub fn probe_opened(name: &str, bytes: &[u8]) -> Option<Probe> {
    if bytes.len() > if crate::compound::is_compound(bytes) { MOST_COMPOUND_BYTES } else { MOST_OPENED_BYTES } {
        return None;
    }
    probe(name, bytes).filter(|p| p.confidence == Confidence::High || !matches!(p.kind, Kind::WordStar | Kind::Protext) || std::str::from_utf8(bytes).is_err())
}

/// The format of a file opened by itself when a reader is sure of it.
#[cfg(test)]
pub fn detect_opened(name: &str, bytes: &[u8]) -> Option<Kind> {
    probe_opened(name, bytes).filter(|p| p.confidence == Confidence::High).map(|p| p.kind)
}

/// A VIEW document and a SpeedScript one, as the tests of other modules use them.
#[cfg(test)]
pub fn view_sample() -> Vec<u8> {
    acorn_view::tests::sample()
}

#[cfg(test)]
pub fn speedscript_sample() -> Vec<u8> {
    speedscript::tests::sample()
}

/// A Tasword text file, a LocoScript 1 document and a Quill one, as the tests of other modules use them.
#[cfg(test)]
pub fn spectrum_pcw_ql_samples() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    (tasword::tests::sample(), locoscript::tests::sample(), quill::tests::sample())
}

/// A fast-saved Word 97 document, for the other modules' tests.
#[cfg(test)]
pub fn word_ole_sample() -> Vec<u8> {
    word_ole::tests::sample(true, true)
}

/// A geoWrite file in its CVT form, for the disk readers' tests.
#[cfg(test)]
pub fn geowrite_sample() -> Vec<u8> {
    geowrite::tests::sample()
}

/// An AtariWriter, an AppleWorks and an AppleWorks GS document, as the tests of other modules use them.
#[cfg(test)]
pub fn atariwriter_sample() -> Vec<u8> {
    atariwriter::tests::sample()
}

#[cfg(test)]
pub fn appleworks_sample() -> Vec<u8> {
    appleworks::tests::sample()
}

#[cfg(test)]
pub fn awgs_sample() -> Vec<u8> {
    awgs::tests::sample()
}

/// Every reader, for choosing one by hand.
pub const ALL_KINDS: [Kind; 27] = [Kind::WordStar, Kind::Ftxt, Kind::ProWrite, Kind::AmigaGuide, Kind::Protext, Kind::FirstWord, Kind::WordPerfect, Kind::Signum, Kind::FinalWriter, Kind::Wordworth, Kind::PipeDream, Kind::AcornView, Kind::SpeedScript, Kind::WindowsWrite, Kind::Quill, Kind::LocoScript, Kind::Tasword, Kind::GeoWrite, Kind::PsionWord, Kind::MsWorks, Kind::WordDos, Kind::WordWin, Kind::WordOle, Kind::MacWrite, Kind::AtariWriter, Kind::AppleWorks, Kind::AppleWorksGs];

pub fn convert(kind: Kind, bytes: &[u8]) -> Result<Doc, String> {
    match kind {
        Kind::WordStar => Ok(wordstar::read(bytes)),
        Kind::Ftxt => ftxt::read(bytes),
        Kind::ProWrite => prowrite::read(bytes),
        Kind::AmigaGuide => Ok(amigaguide::read(bytes)),
        Kind::Protext => Ok(protext::read(bytes)),
        Kind::FirstWord => Ok(firstword::read(bytes)),
        Kind::WordPerfect => wordperfect::read(bytes),
        Kind::Signum => signum::read(bytes),
        Kind::FinalWriter => finalwriter::read(bytes),
        Kind::Wordworth => wordworth::read(bytes),
        Kind::PipeDream => pipedream::read(bytes),
        Kind::AcornView => Ok(acorn_view::read(bytes)),
        Kind::SpeedScript => Ok(speedscript::read(bytes)),
        Kind::WindowsWrite => Ok(windows_write::read(bytes)),
        Kind::Quill => Ok(quill::read(bytes)),
        Kind::LocoScript => Ok(locoscript::read(bytes)),
        Kind::Tasword => Ok(tasword::read(bytes)),
        Kind::GeoWrite => geowrite::read(bytes),
        Kind::PsionWord => psion_word::read(bytes),
        Kind::MsWorks => ms_works::read(bytes),
        Kind::WordDos => word_dos::read(bytes),
        Kind::WordWin => word_win::read(bytes),
        Kind::WordOle => word_ole::read(bytes),
        Kind::MacWrite => macwrite::read(bytes),
        Kind::AtariWriter => atariwriter::read(bytes),
        Kind::AppleWorks => appleworks::read(bytes),
        Kind::AppleWorksGs => awgs::read(bytes),
    }
}

/// The outputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Text,
    Markdown,
    Rtf,
    /// A spreadsheet's cells, comma-separated; any other text a line of its own.
    Csv,
}

impl Target {
    pub fn ending(self) -> &'static str {
        match self {
            Target::Text => "txt",
            Target::Markdown => "md",
            Target::Rtf => "rtf",
            Target::Csv => "csv",
        }
    }

    pub fn write(self, doc: &Doc) -> String {
        match self {
            Target::Text => to_text(doc),
            Target::Markdown => to_markdown(doc),
            Target::Rtf => to_rtf(doc),
            Target::Csv => to_csv(doc),
        }
    }
}

fn paragraph_text(runs: &[Run]) -> String {
    runs.iter().map(|r| if r.style.note { format!("[{}]", r.text) } else { r.text.clone() }).collect()
}

/// Plain text: each paragraph a line, as it was typed; page breaks as form feeds, headers and footers left out.
pub fn to_text(doc: &Doc) -> String {
    let mut out = String::new();
    for block in &doc.blocks {
        match block {
            Block::Paragraph { runs, .. } => {
                out.push_str(paragraph_text(runs).trim_end());
                out.push('\n');
            }
            Block::PageBreak => out.push('\u{C}'),
            Block::Heading { text, .. } => {
                out.push_str(text);
                out.push('\n');
            }
            Block::Header(_) | Block::Footer(_) => {}
            Block::Footnote { label, text } => out.push_str(&format!("[{label}] {text}\n")),
            // A spreadsheet as its rows, the cells a tab apart; its column names aren't part of it.
            Block::Table(rows) => {
                for row in rows.iter().skip(1) {
                    out.push_str(row.join("\t").trim_end());
                    out.push('\n');
                }
            }
        }
    }
    out
}

/// A cell as CSV writes it: quoted when it has a comma, a quote or a line end in it.
fn csv_cell(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) { format!("\"{}\"", text.replace('"', "\"\"")) } else { text.to_string() }
}

/// CSV: a table's rows (not its column names), and any paragraphs as rows of one cell.
pub fn to_csv(doc: &Doc) -> String {
    let mut out = String::new();
    for block in &doc.blocks {
        match block {
            Block::Table(rows) => {
                for row in rows.iter().skip(1) {
                    out.push_str(&row.iter().map(|c| csv_cell(c)).collect::<Vec<_>>().join(","));
                    out.push('\n');
                }
            }
            Block::Paragraph { runs, .. } => {
                out.push_str(&csv_cell(paragraph_text(runs).trim_end()));
                out.push('\n');
            }
            Block::Heading { text, .. } => {
                out.push_str(&csv_cell(text));
                out.push('\n');
            }
            _ => {}
        }
    }
    out
}

/// Text made safe in Markdown, so nothing in it is taken for formatting.
fn markdown_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '|' | '~') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Markdown: lines typed one under another (an address, a list) stay together, each ended by a hard break; a blank
/// line separates them, as it did in the document. Bold and italic are Markdown's own; underline, strikeout, and
/// superscript and subscript are the HTML that Markdown allows. Page breaks are rules.
pub fn to_markdown(doc: &Doc) -> String {
    let mut out = String::new();
    let mut group: Vec<String> = Vec::new();
    // Whether the lines gathered are a list's items, which take no hard breaks between them.
    let mut listing = false;
    let flush = |group: &mut Vec<String>, out: &mut String, listing: &mut bool| {
        let list = std::mem::take(listing);
        if group.is_empty() {
            return;
        }
        let last = group.len() - 1;
        for (i, line) in group.drain(..).enumerate() {
            out.push_str(&line);
            out.push_str(if i == last || list { "\n" } else { "\\\n" });
        }
        out.push('\n');
    };
    let anchors = heading_anchors(&doc.blocks);
    for block in &doc.blocks {
        match block {
            Block::Paragraph { runs, align } => {
                let mut line = String::new();
                let item = list_item(runs);
                let mut skip = item.as_ref().map_or(0, |(_, length)| *length);
                for run in runs {
                    // The list's own mark, which Markdown writes its own way, isn't written again.
                    let taken = skip.min(run.text.len());
                    skip -= taken;
                    if taken < run.text.len() {
                        line.push_str(&markdown_run(&Run { text: run.text[taken..].to_string(), style: run.style, src: None }, &anchors));
                    }
                }
                // Leading spaces would make a code block; an indented first line is indented by nothing here.
                let line = line.trim().to_string();
                if let Some((mark, _)) = item.filter(|_| !line.is_empty()) {
                    if !listing {
                        flush(&mut group, &mut out, &mut listing);
                        listing = true;
                    }
                    group.push(format!("{mark} {line}"));
                    continue;
                }
                if listing {
                    flush(&mut group, &mut out, &mut listing);
                }
                if line.is_empty() {
                    flush(&mut group, &mut out, &mut listing);
                } else if *align == Align::Centre {
                    flush(&mut group, &mut out, &mut listing);
                    out.push_str(&format!("<p align=\"center\">{line}</p>\n\n"));
                } else {
                    group.push(line);
                }
            }
            Block::PageBreak => {
                flush(&mut group, &mut out, &mut listing);
                out.push_str("---\n\n");
            }
            Block::Header(text) | Block::Footer(text) => {
                flush(&mut group, &mut out, &mut listing);
                let which = if matches!(block, Block::Header(_)) { "Header" } else { "Footer" };
                out.push_str(&format!("<!-- {which}: {} -->\n\n", text.replace("--", "- -")));
            }
            Block::Heading { level, text } => {
                flush(&mut group, &mut out, &mut listing);
                out.push_str(&format!("{} {}\n\n", "#".repeat(usize::from((*level).clamp(1, 6))), markdown_escape(text.trim())));
            }
            Block::Footnote { label, text } => {
                flush(&mut group, &mut out, &mut listing);
                out.push_str(&format!("[^{}]: {}\n\n", note_label(label), markdown_escape(text)));
            }
            Block::Table(rows) => {
                flush(&mut group, &mut out, &mut listing);
                let Some((names, cells)) = rows.split_first() else {
                    continue;
                };
                out.push_str(&format!("| {} |\n", names.iter().map(|n| markdown_escape(n)).collect::<Vec<_>>().join(" | ")));
                out.push_str(&format!("|{}\n", "---|".repeat(names.len())));
                for row in cells {
                    out.push_str(&format!("| {} |\n", row.iter().map(|c| markdown_escape(c)).collect::<Vec<_>>().join(" | ")));
                }
                out.push('\n');
            }
        }
    }
    flush(&mut group, &mut out, &mut listing);
    while out.ends_with("\n\n") {
        out.pop();
    }
    out
}

/// Each heading's anchor, as Markdown viewers make them from its text: lower case, spaces as hyphens, punctuation
/// gone, and a number after any made before.
fn heading_anchors(blocks: &[Block]) -> Vec<String> {
    let mut anchors: Vec<String> = Vec::new();
    for block in blocks {
        if let Block::Heading { text, .. } = block {
            let base: String = text.trim().to_lowercase().chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')).map(|c| if c == ' ' { '-' } else { c }).collect();
            let mut anchor = base.clone();
            let mut n = 0;
            while anchors.contains(&anchor) {
                n += 1;
                anchor = format!("{base}-{n}");
            }
            anchors.push(anchor);
        }
    }
    anchors
}

/// A paragraph that's a list's item, as typed: a bullet or a number and a full stop, then a space or tab. Its mark
/// in Markdown, and how many bytes of the paragraph it took.
fn list_item(runs: &[Run]) -> Option<(String, usize)> {
    let text = paragraph_text(runs);
    let start = text.len() - text.trim_start().len();
    let rest = &text[start..];
    let mark_end = if rest.starts_with(['\u{2022}', '\u{B7}', '\u{25CF}', '-', '*']) {
        rest.chars().next()?.len_utf8()
    } else {
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        if digits == 0 || digits > 3 || !rest[digits..].starts_with(['.', ')']) {
            return None;
        }
        digits + 1
    };
    let gap = rest[mark_end..].len() - rest[mark_end..].trim_start_matches([' ', '\t']).len();
    // A tab after the mark is how word processors set out a list; a space will do for a bullet, not for a number,
    // which as often starts a sentence ("1. Introduction").
    if gap == 0 || rest[mark_end..].trim().is_empty() || (!rest[mark_end..].starts_with('\t') && rest.as_bytes()[0].is_ascii_digit()) {
        return None;
    }
    let mark = if rest.as_bytes()[0].is_ascii_digit() { format!("{}.", &rest[..mark_end - 1]) } else { "-".into() };
    Some((mark, start + mark_end + gap))
}

/// A note's label as Markdown takes it in `[^label]`.
fn note_label(label: &str) -> String {
    label.chars().filter(|c| c.is_alphanumeric()).collect()
}

fn markdown_run(run: &Run, anchors: &[String]) -> String {
    if run.style.note {
        return format!("[^{}]", note_label(&run.text));
    }
    let text = markdown_escape(&run.text);
    // Markdown's marks don't take spaces just inside them, so those stay outside.
    let (lead, core, trail) = {
        let start = text.len() - text.trim_start().len();
        let end = text.trim_end().len();
        (&text[..start], &text[start..end.max(start)], &text[end.max(start)..])
    };
    if core.is_empty() {
        return text;
    }
    let s = run.style;
    let mut core = core.to_string();
    if s.superscript {
        core = format!("<sup>{core}</sup>");
    }
    if s.subscript {
        core = format!("<sub>{core}</sub>");
    }
    if s.underline {
        core = format!("<u>{core}</u>");
    }
    if s.strike {
        core = format!("~~{core}~~");
    }
    if s.italic {
        core = format!("*{core}*");
    }
    if s.bold {
        core = format!("**{core}**");
    }
    if let Some(anchor) = s.link.and_then(|n| anchors.get(usize::from(n))) {
        core = format!("[{core}](#{anchor})");
    }
    format!("{lead}{core}{trail}")
}

/// RTF text: its three special characters escaped, and anything past ASCII as a Unicode escape with a `?` for
/// readers that don't know them.
fn rtf_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' | '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            '\t' => out.push_str("\\tab "),
            c if (c as u32) < 0x80 => out.push(c),
            c => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{}?", *unit as i16));
                }
            }
        }
    }
    out
}

/// RTF, as WordPad, Word and LibreOffice read it: Courier, as the documents were typed in a fixed pitch, each
/// paragraph with its alignment and its runs' styles, page breaks, and headers and footers.
pub fn to_rtf(doc: &Doc) -> String {
    let mut out = String::from("{\\rtf1\\ansi\\ansicpg1252\\deff0{\\fonttbl{\\f0\\fmodern Courier New;}}\n\\f0\\fs20\n");
    for block in &doc.blocks {
        match block {
            Block::Header(text) => out.push_str(&format!("{{\\header\\pard {}\\par}}\n", rtf_escape(text))),
            Block::Footer(text) => out.push_str(&format!("{{\\footer\\pard {}\\par}}\n", rtf_escape(text))),
            _ => {}
        }
    }
    for block in &doc.blocks {
        match block {
            Block::Paragraph { runs, align } => {
                out.push_str(match align {
                    Align::Left => "\\pard\\ql ",
                    Align::Centre => "\\pard\\qc ",
                });
                for run in runs {
                    let s = run.style;
                    // A note's mark, with the note itself where RTF keeps it.
                    if s.note {
                        let text = doc.blocks.iter().find_map(|b| match b {
                            Block::Footnote { label, text } if *label == run.text => Some(text.as_str()),
                            _ => None,
                        });
                        let mark = rtf_escape(&run.text);
                        out.push_str(&format!("{{\\super {mark}}}{{\\footnote\\pard {{\\super {mark}}} {}}}", rtf_escape(text.unwrap_or(""))));
                        continue;
                    }
                    let marks: String = [(s.bold, "\\b"), (s.italic, "\\i"), (s.underline, "\\ul"), (s.strike, "\\strike"), (s.superscript, "\\super"), (s.subscript, "\\sub")].iter().filter(|(on, _)| *on).map(|(_, mark)| *mark).collect();
                    if marks.is_empty() {
                        out.push_str(&rtf_escape(&run.text));
                    } else {
                        out.push_str(&format!("{{{marks} {}}}", rtf_escape(&run.text)));
                    }
                }
                out.push_str("\\par\n");
            }
            Block::PageBreak => out.push_str("\\page\n"),
            Block::Table(rows) => {
                // A real table, as WordPad and Word make one, so it's a grid of cells to edit and not tabbed lines.
                let data: Vec<&Vec<String>> = rows.iter().skip(1).collect();
                let columns = data.iter().map(|row| row.len()).max().unwrap_or(0);
                let widths: Vec<i32> = (0..columns).map(|c| data.iter().map(|row| row.get(c).map_or(0, |cell| cell.chars().count())).max().unwrap_or(0).clamp(4, 40) as i32 * 120 + 240).collect();
                for row in data {
                    out.push_str("\\trowd\\trgaph108");
                    let mut edge = 0;
                    for width in &widths {
                        edge += width;
                        out.push_str(&format!("\\clbrdrt\\brdrs\\brdrw10\\clbrdrl\\brdrs\\brdrw10\\clbrdrb\\brdrs\\brdrw10\\clbrdrr\\brdrs\\brdrw10\\cellx{edge}"));
                    }
                    out.push('\n');
                    for column in 0..columns {
                        out.push_str(&format!("\\pard\\intbl\\ql {}\\cell", rtf_escape(row.get(column).map_or("", |cell| cell.as_str()))));
                    }
                    out.push_str("\\row\n");
                }
            }
            Block::Heading { level, text } => {
                let size = match level {
                    1 => 32,
                    2 => 28,
                    _ => 24,
                };
                out.push_str(&format!("\\pard\\ql\\keepn{{\\b\\fs{size} {}}}\\par\n", rtf_escape(text.trim())));
            }
            Block::Header(_) | Block::Footer(_) | Block::Footnote { .. } => {}
        }
    }
    out.push('}');
    out
}

/// Builds paragraphs from styled characters as a reader meets them, joining runs of the same style.
#[derive(Default)]
pub struct Builder {
    pub blocks: Vec<Block>,
    runs: Vec<Run>,
    pub style: Style,
    pub align: Align,
    /// The byte of the file the next character comes from, set by a reader that keeps track.
    pub at: Option<usize>,
    /// How many bytes a character takes in the file.
    pub width: usize,
}

impl Builder {
    pub fn push(&mut self, c: char) {
        let src = self.at.map(|at| (at, at + self.width.max(1)));
        match self.runs.last_mut() {
            Some(run) if run.style == self.style => {
                run.text.push(c);
                if let (Some(have), Some(new)) = (run.src.as_mut(), src) {
                    have.0 = have.0.min(new.0);
                    have.1 = have.1.max(new.1);
                }
            }
            _ => self.runs.push(Run { text: c.to_string(), style: self.style, src }),
        }
    }

    /// How many paragraphs and blocks there are so far, for a marker's place.
    pub fn blocks_so_far(&self) -> usize {
        self.blocks.len() + usize::from(!self.runs.is_empty())
    }

    /// The text of the paragraph so far.
    pub fn current(&self) -> String {
        paragraph_text(&self.runs)
    }

    pub fn end_paragraph(&mut self) {
        let runs = std::mem::take(&mut self.runs);
        self.blocks.push(Block::Paragraph { runs, align: self.align });
        self.align = Align::Left;
    }

    pub fn block(&mut self, block: Block) {
        if !self.runs.is_empty() {
            self.end_paragraph();
        }
        self.blocks.push(block);
    }

    pub fn finish(mut self) -> Vec<Block> {
        if !self.runs.is_empty() {
            self.end_paragraph();
        }
        self.blocks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, style: Style) -> Run {
        Run { text: text.into(), style, src: None }
    }

    fn sample() -> Doc {
        let bold = Style { bold: true, ..Style::default() };
        let under = Style { underline: true, ..Style::default() };
        Doc {
            format: "Test".into(),
            blocks: vec![
                Block::Header("Page header".into()),
                Block::Paragraph { runs: vec![run("Mr. A. Ahab", Style::default())], align: Align::Left },
                Block::Paragraph { runs: vec![run("Titanic Cruise Lines", Style::default())], align: Align::Left },
                Block::Paragraph { runs: vec![], align: Align::Left },
                Block::Paragraph { runs: vec![run("     I am ", Style::default()), run("very", bold), run(" sorry about *the* ", Style::default()), run("deck chairs ", under), run("{costs}", Style::default())], align: Align::Left },
                Block::PageBreak,
                Block::Paragraph { runs: vec![run("Caf\u{E9}", Style::default())], align: Align::Centre },
            ],
            notes: vec![],
            problems: vec![],
        }
    }

    #[test]
    fn plain_text_keeps_the_lines_as_typed() {
        assert_eq!(to_text(&sample()), "Mr. A. Ahab\nTitanic Cruise Lines\n\n     I am very sorry about *the* deck chairs {costs}\n\u{C}Caf\u{E9}\n");
    }

    #[test]
    fn markdown_keeps_lines_together_and_escapes_what_would_be_formatting() {
        assert_eq!(
            to_markdown(&sample()),
            "<!-- Header: Page header -->\n\nMr. A. Ahab\\\nTitanic Cruise Lines\n\nI am **very** sorry about \\*the\\* <u>deck chairs</u> {costs}\n\n---\n\n<p align=\"center\">Caf\u{E9}</p>\n"
        );
    }

    #[test]
    fn rtf_made_from_a_document_reads_back_as_a_page_with_styles_headings_alignment_and_tables() {
        let mut doc = sample();
        doc.blocks.push(Block::Heading { level: 1, text: "A heading".into() });
        doc.blocks.push(Block::Table(vec![vec!["A".into(), "B".into()], vec!["one".into(), "two".into()], vec!["three".into(), "four".into()]]));
        doc.blocks.push(Block::Paragraph { runs: vec![run("After", Style::default())], align: Align::Left });
        let rtf = to_rtf(&doc);
        let page = crate::rtf::parse(rtf.chars().collect());
        let shown = |unit: &crate::rtf::Unit| unit.block.runs.iter().map(|r| r.replace.clone().or_else(|| r.conceal.is_none().then(|| r.text.clone())).unwrap_or_default()).collect::<String>();
        let paragraphs: Vec<&crate::rtf::Unit> = page.items.iter().filter_map(|i| if let crate::rtf::Item::Para(u) = i { Some(u) } else { None }).collect();
        let sorry = paragraphs.iter().find(|u| shown(u).contains("sorry")).unwrap();
        assert!(sorry.block.runs.iter().any(|r| r.look.strong && r.text == "very"));
        assert!(sorry.block.runs.iter().any(|r| r.look.underline && r.text == "deck chairs "));
        assert_eq!(sorry.block.runs.iter().find(|r| r.text.contains("sorry")).map(|r| r.look.face), Some(crate::rich_view::Face::Fixed), "typed in a fixed pitch");
        let centred = paragraphs.iter().find(|u| shown(u).starts_with("Caf")).unwrap();
        assert_eq!(centred.block.para.unwrap().align, crate::rich_view::TextAlign::Centre);
        let heading = paragraphs.iter().find(|u| shown(u) == "A heading").unwrap();
        assert!(heading.block.runs.iter().any(|r| r.look.strong && r.look.half_points == 32));
        let rows: Vec<&crate::rtf::Row> = page.items.iter().filter_map(|i| if let crate::rtf::Item::Row(r) = i { Some(r) } else { None }).collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].cells.iter().map(|c| shown(&c.units[0])).collect::<Vec<_>>(), vec!["three", "four"]);
        assert!(paragraphs.iter().any(|u| shown(u) == "After"));
    }

    #[test]
    fn rtf_carries_styles_alignment_breaks_and_headers() {
        let rtf = to_rtf(&sample());
        assert!(rtf.starts_with("{\\rtf1\\ansi"));
        assert!(rtf.contains("{\\header\\pard Page header\\par}"));
        assert!(rtf.contains("\\pard\\ql      I am {\\b very} sorry about *the* {\\ul deck chairs }\\{costs\\}\\par"));
        assert!(rtf.contains("\\page\n\\pard\\qc Caf\\u233?\\par"));
        assert!(rtf.ends_with('}'));
    }
}

#[cfg(test)]
mod real_documents {
    use crate::media::{self, Entry, Volume};
    use std::path::Path;
    use std::sync::Arc;

    fn walk(volume: &dyn Volume, dir: Option<&Entry>, place: &str, out: &Path, found: &mut Vec<String>, depth: usize) {
        if depth > 8 {
            return;
        }
        for entry in volume.list(dir).unwrap_or_default() {
            let path = format!("{place}/{}", entry.name);
            if entry.is_dir {
                walk(volume, Some(&entry), &path, out, found, depth + 1);
                continue;
            }
            let Ok(bytes) = volume.read(&entry) else {
                continue;
            };
            if let Some(kind) = super::detect(&entry.open_name, &bytes) {
                let Ok(doc) = super::convert(kind, &bytes) else { continue };
                let stem = path.replace(['/', '\\', ':', '!'], "_");
                for target in [super::Target::Text, super::Target::Markdown, super::Target::Rtf] {
                    std::fs::write(out.join(format!("{stem}.{}", target.ending())), target.write(&doc)).unwrap();
                }
                found.push(format!("{path}\t{}\t{}", kind.name(), doc.notes.join(" ")));
            } else if media::is_nested_image(&entry.open_name, &bytes)
                && let Ok(inner) = media::open(Arc::new(bytes), &entry.open_name)
            {
                walk(&*inner, None, &format!("{path}!"), out, found, depth + 1);
            }
        }
    }

    /// Every document a reader here knows, on every real disk in ..\testmedia, converted all three ways into
    /// ..\testmedia\limoniter-documents for comparing with other converters, and listed in its index.txt.
    #[test]
    fn real_documents_convert() {
        let root = Path::new("../testmedia");
        let Ok(folders) = std::fs::read_dir(root) else {
            return;
        };
        let out = root.join("limoniter-documents");
        std::fs::create_dir_all(&out).unwrap();
        let mut found = Vec::new();
        // Images and loose documents, one and two folders down.
        let mut files: Vec<_> = Vec::new();
        let mut pending: Vec<(std::path::PathBuf, usize)> = folders.flatten().map(|f| (f.path(), 0)).collect();
        while let Some((path, depth)) = pending.pop() {
            if path.file_name().is_some_and(|n| n.to_string_lossy().starts_with("limoniter-")) {
                continue;
            }
            if path.is_dir() && depth < 2 {
                pending.extend(std::fs::read_dir(&path).unwrap().flatten().map(|e| (e.path(), depth + 1)));
            } else if path.is_file() && depth > 0 {
                files.push(path);
            }
        }
        files.sort();
        for file in files {
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            let bytes = std::fs::read(&file).unwrap();
            if !media::is_image(&name, &bytes[..bytes.len().min(0x8800)], bytes.len() as u64) {
                if let Some(kind) = super::detect(&name, &bytes) {
                    let Ok(doc) = super::convert(kind, &bytes) else { continue };
                    for target in [super::Target::Text, super::Target::Markdown, super::Target::Rtf] {
                        std::fs::write(out.join(format!("{name}.{}", target.ending())), target.write(&doc)).unwrap();
                    }
                    found.push(format!("{name}\t{}\t{}", kind.name(), doc.notes.join(" ")));
                }
                continue;
            }
            if let Ok(volume) = media::open(Arc::new(bytes), &name) {
                walk(&*volume, None, &name, &out, &mut found, 0);
            }
        }
        std::fs::write(out.join("index.txt"), found.join("\n")).unwrap();
    }
}

#[cfg(test)]
mod detecting {
    use super::*;

    /// Word for DOS and Windows Write share a header: Write fills the word at 96, Word leaves it 0. A Word file is
    /// Word's (both readers only suspect it, and Word is asked first); a Write file is Write's, surely.
    #[test]
    fn word_for_dos_and_windows_write_are_told_apart() {
        let word = probe("letter.doc", &word_dos::tests::sample()).expect("a document");
        assert_eq!((word.kind, word.confidence), (Kind::WordDos, Confidence::Medium));
        let write = probe("letter.wri", &windows_write::tests::sample()).expect("a document");
        assert_eq!((write.kind, write.confidence), (Kind::WindowsWrite, Confidence::High));
    }

    /// Each sample word-processor document is taken for its own format, not another's.
    #[test]
    fn each_sample_document_is_detected_as_its_own_format() {
        let folder = std::path::Path::new("../testmedia/wp");
        let expected = [
            ("1STWORD.EX", Kind::FirstWord),
            ("Printtest", Kind::FirstWord),
            ("Convert Notes", Kind::ProWrite),
            ("Memo", Kind::ProWrite),
            ("colorsdoc.prw", Kind::ProWrite),
            ("Doc.textcraft", Kind::Ftxt),
            ("TextCfraft.doc", Kind::Ftxt),
            ("PROTEXT.EX", Kind::Protext),
            ("TUTOR1", Kind::Protext),
            ("zorro.guide", Kind::AmigaGuide),
            ("amiga-wp41-report.lrn", Kind::WordPerfect),
            ("st-wp-printer.tst", Kind::WordPerfect),
            ("dos-wp42-table.lrn", Kind::WordPerfect),
            ("dos-wp50-past.wkb", Kind::WordPerfect),
            ("dos-wp51-april93.cal", Kind::WordPerfect),
            ("signum-physik.sdo", Kind::Signum),
            ("finalwriter-fax-cover", Kind::FinalWriter),
            ("wordworth2-designers", Kind::Wordworth),
            ("wordworth5-frames", Kind::Wordworth),
        ];
        for (name, kind) in expected {
            let Ok(bytes) = std::fs::read(folder.join(name)) else { continue };
            assert_eq!(detect(name, &bytes), Some(kind), "{name}");
        }
    }
    /// A file with an IFF form of this type, as short as can be.
    fn iff(kind: &[u8; 4]) -> Vec<u8> {
        let mut bytes = b"FORM\0\0\0\x04".to_vec();
        bytes.extend(kind);
        bytes
    }

    #[test]
    fn each_reader_says_how_sure_it_is_and_why() {
        let high = |name: &str, bytes: &[u8], kind: Kind| {
            let p = probe(name, bytes).unwrap_or_else(|| panic!("{kind:?} not found"));
            assert_eq!((p.kind, p.confidence), (kind, Confidence::High), "{kind:?}: {}", p.evidence);
            assert!(p.evidence.len() > 8, "evidence in words: {}", p.evidence);
            assert_eq!(detect(name, bytes), Some(kind), "detect still works for its callers");
            assert_eq!(detect_opened(name, bytes), Some(kind));
        };
        high("x", &iff(b"FTXT"), Kind::Ftxt);
        high("x", &iff(b"WORD"), Kind::ProWrite);
        high("x", &iff(b"SWRT"), Kind::FinalWriter);
        high("x", &iff(b"WOWO"), Kind::Wordworth);
        high("x", b"sdoc0001\0\0\0\0\0\0\0\0", Kind::Signum);
        high("x", b"@database test\n@node main\n", Kind::AmigaGuide);
        high("x", b"%OP%C00\r\n%CO:A,0,10%\r\n", Kind::PipeDream);
        let mut ws5 = wordstar::tests::header_for(0x60, "HPLJIII");
        ws5.extend(b"Some text,\r\n and marked word ends.\r\n");
        high("x", &ws5, Kind::WordStar);
        high("x", &wordstar::tests::sample5(), Kind::WordStar);
        // A file that merely starts like the header is not as sure.
        let mut loose = vec![0x1D, 0x7D];
        loose.resize(140, b' ');
        loose.push(0xE1);
        assert_eq!(probe("x", &loose).unwrap().confidence, Confidence::Medium);
        let mut wp5 = b"\xFFWPC".to_vec();
        wp5.extend(16u32.to_le_bytes());
        wp5.extend([0, 0x0A, 0, 1, 0, 0, 0, 0]);
        wp5.extend(b"text");
        high("x", &wp5, Kind::WordPerfect);
        high("x", &crate::legacy_docs::view_sample(), Kind::AcornView);
        high("x", &crate::legacy_docs::speedscript_sample(), Kind::SpeedScript);
        high("x", &windows_write::tests::sample(), Kind::WindowsWrite);
        high("x", &quill::tests::sample(), Kind::Quill);
        high("x", &locoscript::tests::sample(), Kind::LocoScript);
        high("x", &crate::legacy_docs::atariwriter_sample(), Kind::AtariWriter);
        high("x", &crate::legacy_docs::appleworks_sample(), Kind::AppleWorks);
        high("x", &crate::legacy_docs::awgs_sample(), Kind::AppleWorksGs);
    }

    #[test]
    fn a_reader_that_only_suspects_says_medium_and_the_page_is_not_opened() {
        let ws = b"Dear Sir, this letter\x8D\nis written in\x8D\nWordStar, as they were.\r\n";
        let p = probe_opened("LETTER.WS", ws).unwrap();
        assert_eq!((p.kind, p.confidence), (Kind::WordStar, Confidence::Medium));
        assert!(p.evidence.contains("soft line ends"));
        assert_eq!(Confidence::Low.name(), "low");
        assert_eq!(detect_opened("LETTER.WS", ws), None, "medium isn't enough to open as a page");
        assert_eq!(detect("LETTER.WS", ws), Some(Kind::WordStar));
    }

    #[test]
    fn files_that_are_not_documents_are_not_taken_for_any() {
        let mut random = Vec::new();
        let mut x: u32 = 0x1234_5678;
        for _ in 0..4096 {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            random.push((x >> 24) as u8);
        }
        let spectrum_basic: &[u8] = &[0x00, 0x0A, 0x0C, 0x00, 0xF5, 0x22, 0x48, 0x49, 0x22, 0x0D, 0x00, 0x14, 0x05, 0x00, 0xEC, 0x31, 0x0E, 0, 0, 1, 0, 0, 0x0D];
        let bbc_basic: &[u8] = &[0x0D, 0, 10, 20, 0xE5, 0x8D, 0x54, 0x4A, 0x40, b':', 0xF1, b'"', b'H', b'I', b' ', b'T', b'H', b'E', b'R', b'E', b'"', 0x0D, 0xFF];
        let c64_basic: &[u8] = &[0x01, 0x08, 0x0C, 0x08, 0x0A, 0x00, 0x99, 0x22, 0x48, 0x49, 0x22, 0x00, 0x00, 0x00];
        let ilbm = iff(b"ILBM");
        let text = "Dear all,\nThis is an ordinary note in UTF-8, with caf\u{E9} and a list:\n- one\n- two\n".as_bytes();
        let crlf = b"Plain text with DOS line ends.\r\nSecond line.\r\nThird line here too.\r\n";
        for (what, bytes) in [("random bytes", &random[..]), ("Spectrum BASIC", spectrum_basic), ("BBC BASIC", bbc_basic), ("C64 BASIC", c64_basic), ("an IFF picture", &ilbm), ("UTF-8 text", text), ("DOS text", crlf), ("zeros", &[0u8; 300][..]), ("nothing", &[][..])] {
            assert_eq!(probe_opened("FILE", bytes), None, "{what}");
        }
    }

    #[test]
    fn saved_as_rtf_a_document_reads_back_with_its_text_and_styles() {
        let doc = convert(Kind::AcornView, &view_sample()).unwrap();
        let rtf = to_rtf(&doc);
        let page = crate::rtf::parse(rtf.chars().collect());
        let text = page.plain_text(0, page.chars.len());
        assert!(text.contains("This is bold and under, for \u{A3}5."), "{text}");
        assert!(text.contains("Dear Dad") && text.contains("Page two"));
        let paragraph = page.items.iter().find_map(|i| match i {
            crate::rtf::Item::Para(u) if u.block.runs.iter().any(|r| r.text.contains("bold")) => Some(u),
            _ => None,
        });
        let runs = &paragraph.unwrap().block.runs;
        assert!(runs.iter().any(|r| r.look.strong && r.text == "bold") && runs.iter().any(|r| r.look.underline && r.text == "under"));
    }
}
