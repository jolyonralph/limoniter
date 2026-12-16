//! Editing a Markdown file as it reads. This turns the text into the blocks `rich_view` draws, with the markup kept
//! in place and hidden until the caret comes near it, and holds the edits the bar and the keys make. The text buffer
//! is the only truth: nothing here writes the file out, and every edit is an edit of the buffer where the person is.

use crate::rich_view::{BlockKind, Conceal, Format, Look, RichBlock, Run, Span};
use crate::text_buffer::TextBuffer;
use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};
use std::sync::Arc;

/// The file as blocks, and which block each line is in.
pub struct Parsed {
    pub blocks: Vec<RichBlock>,
    pub line_block: Vec<usize>,
}

// ---------------------------------------------------------------------------------------------------------------
// Reading the text

/// The whole text, with the means to turn a byte place into a line or a character count.
struct Source {
    text: String,
    line_starts: Vec<usize>,
    /// The character number of each byte, for text that isn't all ASCII.
    chars: Option<Vec<u32>>,
}

impl Source {
    fn new(lines: &[Arc<str>]) -> Self {
        let mut text = String::with_capacity(lines.iter().map(|line| line.len() + 1).sum());
        let mut line_starts = Vec::with_capacity(lines.len());
        for (number, line) in lines.iter().enumerate() {
            if number > 0 {
                text.push('\n');
            }
            line_starts.push(text.len());
            text.push_str(line);
        }
        let chars = (!text.is_ascii()).then(|| {
            let mut counts = vec![0u32; text.len() + 1];
            let mut count = 0u32;
            for (at, character) in text.char_indices() {
                for slot in &mut counts[at..at + character.len_utf8()] {
                    *slot = count;
                }
                count += 1;
            }
            counts[text.len()] = count;
            counts
        });
        Self { text, line_starts, chars }
    }

    fn char_of(&self, byte: usize) -> usize {
        let byte = byte.min(self.text.len());
        match &self.chars {
            Some(chars) => chars[byte] as usize,
            None => byte,
        }
    }

    fn line_of(&self, byte: usize) -> usize {
        self.line_starts.partition_point(|start| *start <= byte).saturating_sub(1)
    }

    fn line_end(&self, line: usize) -> usize {
        match self.line_starts.get(line + 1) {
            Some(next) => next - 1,
            None => self.text.len(),
        }
    }

}

#[derive(Clone, Debug)]
enum LeafKind {
    Paragraph,
    Heading(u8),
    Code(Option<String>),
    Html,
    Table,
    Rule,
}

#[derive(Clone, Debug)]
enum What {
    /// What the parser says the text is, which differs from its source for an escape or an entity.
    Text(String),
    SoftBreak,
    HardBreak,
    Html,
    Task(bool),
    Image(String, String),
    CodeSpan,
    /// A formula written between dollar signs, and whether it has two on each side.
    Math(String, bool),
}

#[derive(Clone, Debug)]
struct Seg {
    start: usize,
    end: usize,
    look: Look,
    link: Option<String>,
    what: What,
}

#[derive(Clone, Debug)]
struct Group {
    format: Format,
    start: usize,
    end: usize,
}

#[derive(Clone, Debug)]
struct Leaf {
    kind: LeafKind,
    start: usize,
    end: usize,
    segs: Vec<Seg>,
    groups: Vec<Group>,
    indent: usize,
    quote: usize,
    marker: Option<String>,
}

impl Leaf {
    fn new(kind: LeafKind, start: usize, end: usize, indent: usize, quote: usize, marker: Option<String>) -> Self {
        Self { kind, start, end, segs: Vec::new(), groups: Vec::new(), indent, quote, marker }
    }
}

/// What the events say, a leaf (a paragraph, a heading, a box of code...) at a time.
struct Walk {
    base: usize,
    leaves: Vec<Leaf>,
    current: Option<Leaf>,
    lists: Vec<Option<u64>>,
    quote: usize,
    pending: Option<(String, usize)>,
    strong: usize,
    italic: usize,
    strike: usize,
    link: Option<String>,
    image: Option<(usize, usize, String, String)>,
    in_table: bool,
    in_html: bool,
}

impl Walk {
    fn look(&self) -> Look {
        Look { strong: self.strong > 0, italic: self.italic > 0, strike: self.strike > 0, linked: self.link.is_some(), ..Look::default() }
    }

    fn open(&mut self, kind: LeafKind, start: usize, end: usize) {
        self.close();
        let marker = self.pending.take().map(|(marker, _)| marker);
        self.current = Some(Leaf::new(kind, start, end, self.lists.len(), self.quote, marker));
    }

    /// Text straight in a list item has no paragraph round it, so one is opened for it.
    fn ensure(&mut self, start: usize, end: usize) {
        if self.current.is_none() {
            self.open(LeafKind::Paragraph, start, end);
        }
    }

    fn close(&mut self) {
        if let Some(leaf) = self.current.take() {
            self.leaves.push(leaf);
        }
    }

    /// An item with nothing of its own in it (so far as the events say) still has its marker.
    fn empty_item(&mut self) {
        if let Some((marker, start)) = self.pending.take() {
            self.leaves.push(Leaf::new(LeafKind::Paragraph, start, start, self.lists.len(), self.quote, Some(marker)));
        }
    }

    fn push_seg(&mut self, start: usize, end: usize, what: What, look: Look) {
        let link = self.link.clone();
        if let Some(leaf) = self.current.as_mut() {
            leaf.end = leaf.end.max(end);
            leaf.segs.push(Seg { start, end, look, link, what });
        }
    }

    fn group(&mut self, format: Format, start: usize, end: usize) {
        if let Some(leaf) = self.current.as_mut() {
            leaf.groups.push(Group { format, start, end });
        }
    }
}

fn walk(text: &str, base: usize) -> Vec<Leaf> {
    let mut w = Walk { base, leaves: Vec::new(), current: None, lists: Vec::new(), quote: 0, pending: None, strong: 0, italic: 0, strike: 0, link: None, image: None, in_table: false, in_html: false };
    for (event, range) in Parser::new_ext(text, crate::preview::MARKDOWN_OPTIONS).into_offset_iter() {
        let (start, end) = (range.start + w.base, range.end + w.base);
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => w.open(LeafKind::Paragraph, start, end),
                Tag::Heading { level, .. } => w.open(LeafKind::Heading(level as u8), start, end),
                Tag::BlockQuote(_) => {
                    w.close();
                    w.quote += 1;
                }
                Tag::List(first) => {
                    w.close();
                    w.empty_item();
                    w.lists.push(first);
                }
                Tag::Item => {
                    w.close();
                    w.empty_item();
                    let marker = match w.lists.last_mut() {
                        Some(Some(number)) => {
                            *number += 1;
                            format!("{}.", *number - 1)
                        }
                        _ => "\u{2022}".to_string(),
                    };
                    w.pending = Some((marker, start));
                }
                Tag::CodeBlock(kind) => {
                    let language = match &kind {
                        CodeBlockKind::Fenced(info) => crate::rmarkdown::chunk_language(info).or_else(|| info.split_whitespace().next().map(|word| word.trim_matches(['{', '}', '.']).to_string()).filter(|word| !word.is_empty())),
                        CodeBlockKind::Indented => None,
                    };
                    w.open(LeafKind::Code(language), start, end);
                }
                Tag::Table(_) => {
                    w.open(LeafKind::Table, start, end);
                    w.in_table = true;
                }
                Tag::HtmlBlock => {
                    w.open(LeafKind::Html, start, end);
                    w.in_html = true;
                }
                Tag::Strong if !w.in_table => {
                    w.ensure(start, end);
                    w.strong += 1;
                    w.group(Format::Bold, start, end);
                }
                Tag::Emphasis if !w.in_table => {
                    w.ensure(start, end);
                    w.italic += 1;
                    w.group(Format::Italic, start, end);
                }
                Tag::Strikethrough if !w.in_table => {
                    w.ensure(start, end);
                    w.strike += 1;
                    w.group(Format::Strike, start, end);
                }
                Tag::Link { dest_url, .. } if !w.in_table => {
                    w.ensure(start, end);
                    w.link = crate::preview::markdown_link(&dest_url);
                    w.group(Format::Link, start, end);
                }
                Tag::Image { dest_url, .. } if !w.in_table => {
                    w.ensure(start, end);
                    w.image = Some((start, end, dest_url.to_string(), String::new()));
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::CodeBlock => w.close(),
                TagEnd::Table => {
                    w.in_table = false;
                    w.close();
                }
                TagEnd::HtmlBlock => {
                    w.in_html = false;
                    w.close();
                }
                TagEnd::Item => {
                    w.close();
                    w.empty_item();
                }
                TagEnd::BlockQuote(_) => {
                    w.close();
                    w.quote = w.quote.saturating_sub(1);
                }
                TagEnd::List(_) => {
                    w.close();
                    w.lists.pop();
                }
                TagEnd::Strong if !w.in_table => w.strong = w.strong.saturating_sub(1),
                TagEnd::Emphasis if !w.in_table => w.italic = w.italic.saturating_sub(1),
                TagEnd::Strikethrough if !w.in_table => w.strike = w.strike.saturating_sub(1),
                TagEnd::Link if !w.in_table => w.link = None,
                TagEnd::Image if !w.in_table => {
                    if let Some((from, to, dest, alt)) = w.image.take() {
                        let look = w.look();
                        w.push_seg(from, to, What::Image(dest, alt), look);
                    }
                }
                _ => {}
            },
            Event::Text(text) => {
                if let Some((_, _, _, alt)) = w.image.as_mut() {
                    alt.push_str(&text);
                    continue;
                }
                if w.in_table || w.in_html {
                    continue;
                }
                if w.current.as_ref().is_some_and(|leaf| matches!(leaf.kind, LeafKind::Code(_))) {
                    w.push_seg(start, end, What::Text(text.to_string()), Look::default());
                } else {
                    w.ensure(start, end);
                    let look = w.look();
                    w.push_seg(start, end, What::Text(text.to_string()), look);
                }
            }
            Event::Code(_) if !w.in_table && w.image.is_none() => {
                w.ensure(start, end);
                w.group(Format::Code, start, end);
                let look = Look { code: true, ..w.look() };
                w.push_seg(start, end, What::CodeSpan, look);
            }
            Event::InlineHtml(_) if !w.in_table && !w.in_html && w.image.is_none() => {
                w.ensure(start, end);
                let look = Look { code: true, ..Look::default() };
                w.push_seg(start, end, What::Html, look);
            }
            Event::InlineMath(tex) if !w.in_table && w.image.is_none() => {
                w.ensure(start, end);
                let look = w.look();
                w.push_seg(start, end, What::Math(tex.to_string(), false), look);
            }
            Event::DisplayMath(tex) if !w.in_table && w.image.is_none() => {
                w.ensure(start, end);
                let look = w.look();
                w.push_seg(start, end, What::Math(tex.to_string(), true), look);
            }
            Event::SoftBreak if w.current.is_some() && !w.in_table => w.push_seg(start, end, What::SoftBreak, Look::default()),
            Event::HardBreak if w.current.is_some() && !w.in_table => w.push_seg(start, end, What::HardBreak, Look::default()),
            Event::TaskListMarker(done) => {
                w.ensure(start, end);
                w.push_seg(start, end, What::Task(done), Look::default());
            }
            Event::Rule => {
                w.close();
                w.open(LeafKind::Rule, start, end);
                w.close();
            }
            _ => {}
        }
    }
    w.close();
    w.empty_item();
    w.leaves
}

// ---------------------------------------------------------------------------------------------------------------
// Making blocks

/// Splits text at its tabs, which are drawn as spaces in a step of their own.
fn push_text(runs: &mut Vec<Run>, start: usize, text: &str, template: &Run) {
    let mut at = start;
    let mut piece = String::new();
    let flush = |runs: &mut Vec<Run>, piece: &mut String, at: &mut usize| {
        if !piece.is_empty() {
            let mut run = template.clone();
            run.start = *at;
            run.end = *at + piece.chars().count();
            run.text = std::mem::take(piece);
            *at = run.end;
            runs.push(run);
        }
    };
    for character in text.chars() {
        if character == '\t' {
            flush(runs, &mut piece, &mut at);
            let mut run = template.clone();
            run.start = at;
            run.end = at + 1;
            run.text = "\t".to_string();
            run.replace = Some("    ".to_string());
            at += 1;
            runs.push(run);
        } else {
            piece.push(character);
        }
    }
    flush(runs, &mut piece, &mut at);
    // Text with nothing in it still has a place.
    if text.is_empty() && !matches!(runs.last(), Some(run) if run.start == start && run.end == start) {
        let mut run = template.clone();
        run.start = start;
        run.end = start;
        run.text = String::new();
        runs.push(run);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Piece {
    Content,
    Mark,
    Newline,
}

struct Builder<'a> {
    src: &'a Source,
    /// Where the block starts, in bytes and in characters.
    byte: usize,
    chars: usize,
    zone: (usize, usize),
}

impl Builder<'_> {
    fn rel(&self, byte: usize) -> usize {
        self.src.char_of(byte) - self.chars
    }

    fn line_zone(&self, byte: usize) -> (usize, usize) {
        let line = self.src.line_of(byte);
        (self.rel(self.src.line_starts[line]), self.rel(self.src.line_end(line)))
    }
}

/// A run of markup that is hidden unless the selection touches its zone.
fn mark_run(runs: &mut Vec<Run>, start: usize, text: &str, zone: (usize, usize), atomic: bool, instead: &str) {
    let mut template = Run::new(start, "", Look::default());
    template.conceal = Some(Conceal { zone, instead: instead.to_string() });
    template.mark = true;
    template.atomic = atomic;
    push_text(runs, start, text, &template);
}

fn leaf_to_block(src: &Source, leaf: &Leaf, first_line: usize, last_line: usize, folder_picture: bool) -> RichBlock {
    let byte = src.line_starts[first_line];
    let end_byte = src.line_end(last_line);
    let b = Builder { src, byte, chars: src.char_of(byte), zone: (0, 0) };
    let len = b.rel(end_byte);
    let whole = (0, len);
    let b = Builder { zone: whole, ..b };
    let mut runs: Vec<Run> = Vec::new();
    let mut spans: Vec<Span> = Vec::new();
    let mut rows = Vec::new();
    let mut kind = match &leaf.kind {
        LeafKind::Paragraph => BlockKind::Text { heading: 0 },
        LeafKind::Heading(level) => BlockKind::Text { heading: *level },
        LeafKind::Code(language) => BlockKind::Code(language.clone()),
        LeafKind::Html => BlockKind::Raw,
        LeafKind::Table => BlockKind::Table,
        LeafKind::Rule => BlockKind::Rule,
    };
    let text = &src.text[byte..end_byte];

    // A paragraph of only a picture is the picture.
    if let (LeafKind::Paragraph, [seg]) = (&leaf.kind, leaf.segs.as_slice())
        && let What::Image(dest, alt) = &seg.what
    {
        // A picture beside the file, if the file has a place to be beside; or one from the internet, shown when asked for.
        let dest = dest.trim();
        if dest.starts_with("http://") || dest.starts_with("https://") {
            kind = BlockKind::Picture { path: dest.to_string(), alt: alt.clone() };
        } else if let Some(path) = crate::preview::local_path(dest).filter(|path| crate::preview::is_picture_file(path))
            && folder_picture
        {
            kind = BlockKind::Picture { path, alt: alt.clone() };
        }
    }

    // A box of Mermaid, or a paragraph of only a displayed formula, is drawn as what it says.
    if let LeafKind::Code(Some(language)) = &leaf.kind
        && language.eq_ignore_ascii_case("mermaid")
    {
        let source: String = leaf.segs.iter().filter_map(|seg| if let What::Text(text) = &seg.what { Some(text.as_str()) } else { None }).collect();
        kind = BlockKind::Figure { what: "mermaid".to_string(), source };
    }
    if let (LeafKind::Paragraph, [seg]) = (&leaf.kind, leaf.segs.as_slice())
        && let What::Math(tex, true) = &seg.what
    {
        kind = BlockKind::Figure { what: "math".to_string(), source: tex.trim().to_string() };
    }

    match &kind {
        BlockKind::Rule | BlockKind::Picture { .. } => mark_run(&mut runs, 0, text, whole, false, ""),
        BlockKind::Figure { what, .. } if what == "math" => mark_run(&mut runs, 0, text, whole, false, ""),
        BlockKind::Table => {
            let mut template = Run::new(0, "", Look { mono: true, ..Look::default() });
            template.conceal = Some(Conceal { zone: whole, instead: String::new() });
            push_text(&mut runs, 0, text, &template);
            rows = crate::preview::markdown(text).into_iter().find_map(|block| match block.kind {
                crate::preview::BlockKind::Table(rows) => Some(rows),
                _ => None,
            }).unwrap_or_default();
        }
        BlockKind::Raw => {
            let template = Run::new(0, "", Look { mono: true, ..Look::default() });
            push_text(&mut runs, 0, text, &template);
        }
        _ => text_runs(&b, leaf, &kind, end_byte, &mut runs, &mut spans),
    }
    // Everything of a figure's source comes and goes together.
    if matches!(kind, BlockKind::Figure { .. }) {
        for run in &mut runs {
            if run.conceal.is_none() {
                run.conceal = Some(Conceal { zone: whole, instead: String::new() });
            }
        }
    }
    if runs.is_empty() {
        let mut empty = Run::new(0, "", Look::default());
        empty.conceal = Some(Conceal { zone: whole, instead: String::new() });
        runs.push(empty);
    }
    let marker = leaf.marker.clone().map(|marker| {
        let at = runs.first().filter(|run| run.mark && run.conceal.is_some()).map(|_| 0);
        (marker, at)
    });
    let mut block = RichBlock::new(kind, first_line, last_line, runs);
    block.indent = leaf.indent;
    block.quote = leaf.quote;
    block.marker = marker;
    block.spans = spans;
    block.rows = rows;
    block.seal()
}

/// The runs of a paragraph, heading or box of code: what the parser found as text, and everything between as markup.
fn text_runs(b: &Builder, leaf: &Leaf, kind: &BlockKind, end_byte: usize, runs: &mut Vec<Run>, spans: &mut Vec<Span>) {
    let code = matches!(kind, BlockKind::Code(_) | BlockKind::Figure { .. });
    let heading = matches!(kind, BlockKind::Text { heading } if *heading > 0);
    let whole_zone = code || heading;
    let mut segs: Vec<Seg> = leaf.segs.clone();
    segs.sort_by_key(|seg| seg.start);

    // Code is read as pieces first, so that a line break next to a fence can go with it.
    if code {
        code_runs(b, &segs, end_byte, runs);
        return;
    }
    let mut cursor = b.byte;
    let mut after_task = false;
    for seg in &segs {
        let (start, end) = (seg.start.max(cursor), seg.end);
        if end <= start || start >= end_byte {
            continue;
        }
        gap(b, leaf, cursor, start, whole_zone, after_task, runs);
        emit_seg(b, seg, start, end, runs);
        after_task = matches!(seg.what, What::Task(_));
        cursor = end;
    }
    gap(b, leaf, cursor, end_byte, whole_zone, after_task, runs);

    // The formats, for the bar and for taking marks off again.
    for group in &leaf.groups {
        let (from, to) = (group.start.max(b.byte), group.end.min(end_byte));
        if from >= to {
            continue;
        }
        let inside: Vec<&Seg> = segs.iter().filter(|seg| seg.start >= from && seg.end <= to && !matches!(seg.what, What::Task(_))).collect();
        let (open, close) = if group.format == Format::Code {
            // The ticks round a code span are part of what the parser calls its text.
            let source = &b.src.text[from..to];
            let ticks = source.chars().take_while(|c| *c == '`').count();
            (ticks, source.chars().rev().take_while(|c| *c == '`').count().min(source.chars().count().saturating_sub(ticks)))
        } else {
            match (inside.first(), inside.last()) {
                (Some(first), Some(last)) => (b.rel(first.start) - b.rel(from), b.rel(to) - b.rel(last.end)),
                _ => ((b.rel(to) - b.rel(from)) / 2, (b.rel(to) - b.rel(from)) / 2),
            }
        };
        spans.push(Span { format: group.format, start: b.rel(from), end: b.rel(to), open, close });
    }
}

/// The innermost format group that holds a stretch of the source.
fn group_of(leaf: &Leaf, start: usize, end: usize) -> Option<&Group> {
    leaf.groups.iter().filter(|group| group.start <= start && end <= group.end).min_by_key(|group| group.end - group.start)
}

/// Markup between what was read as text: a heading's `##`, a quote's `>`, a list's `-`, a link's `](address)`.
fn gap(b: &Builder, leaf: &Leaf, from: usize, to: usize, whole_zone: bool, after_task: bool, runs: &mut Vec<Run>) {
    if from >= to {
        return;
    }
    let text = &b.src.text[from..to];
    let mut at = from;
    for piece in text.split_inclusive('\n') {
        let (body, newline) = match piece.strip_suffix('\n') {
            Some(body) => (body, true),
            None => (piece, false),
        };
        if !body.is_empty() {
            let (start, end) = (at, at + body.len());
            let rel = b.rel(start);
            if let Some(group) = group_of(leaf, start, end) {
                mark_run(runs, rel, body, (b.rel(group.start), b.rel(group.end)), true, "");
            } else if whole_zone {
                mark_run(runs, rel, body, b.zone, false, "");
            } else {
                let line = b.src.line_of(start);
                let at_line_start = start == b.src.line_starts[line];
                let at_line_end = end == b.src.line_end(line);
                if at_line_start || at_line_end || after_task {
                    mark_run(runs, rel, body, b.line_zone(start), false, "");
                } else {
                    // Something like an escaping backslash, which only shows when the caret is against it.
                    mark_run(runs, rel, body, (rel, b.rel(end)), true, "");
                }
            }
        }
        if newline {
            let start = at + body.len();
            let rel = b.rel(start);
            if whole_zone {
                mark_run(runs, rel, "\n", b.zone, false, "");
            } else {
                let mut run = Run::new(rel, "\n", Look::default());
                run.replace = Some(" ".to_string());
                runs.push(run);
            }
        }
        at += piece.len();
    }
}

/// Draws a parsed piece of text.
fn emit_seg(b: &Builder, seg: &Seg, start: usize, end: usize, runs: &mut Vec<Run>) {
    let rel = b.rel(start);
    let source = &b.src.text[start..end];
    let zone = b.line_zone(start);
    match &seg.what {
        What::Text(text) => {
            let mut template = Run::new(rel, "", seg.look);
            template.link = seg.link.clone();
            if text == source || source.contains('\t') {
                push_text(runs, rel, source, &template);
            } else {
                // An escape or an entity: drawn as what it means, and as it's written when the caret is against it.
                template.conceal = Some(Conceal { zone: (rel, b.rel(end)), instead: text.clone() });
                template.atomic = true;
                push_text(runs, rel, source, &template);
            }
        }
        What::SoftBreak => {
            let mut run = Run::new(rel, source, Look::default());
            run.replace = Some(" ".to_string());
            runs.push(run);
        }
        What::HardBreak => {
            let mut run = Run::new(rel, source, Look::default());
            run.conceal = Some(Conceal { zone: (rel, b.rel(end)), instead: "\n".to_string() });
            run.atomic = true;
            run.mark = true;
            runs.push(run);
        }
        What::Html | What::CodeSpan => {
            if matches!(seg.what, What::CodeSpan) {
                // The backticks are marks, the code between them is the text.
                let ticks_open = source.chars().take_while(|c| *c == '`').count();
                let ticks_close = source.chars().rev().take_while(|c| *c == '`').count().min(source.chars().count().saturating_sub(ticks_open));
                let length = source.chars().count();
                let inner_start = rel + ticks_open;
                let inner_end = rel + length - ticks_close;
                let group = (rel, rel + length);
                mark_run(runs, rel, &source[..ticks_open], group, true, "");
                let mut template = Run::new(inner_start, "", seg.look);
                template.link = seg.link.clone();
                let inner = &source[ticks_open..source.len() - ticks_close];
                push_text(runs, inner_start, inner, &template);
                mark_run(runs, inner_end, &source[source.len() - ticks_close..], group, true, "");
            } else {
                let template = Run::new(rel, "", seg.look);
                push_text(runs, rel, source, &template);
            }
        }
        What::Task(done) => {
            let mut run = Run::new(rel, source, Look::default());
            run.conceal = Some(Conceal { zone, instead: if *done { "\u{2611} " } else { "\u{2610} " }.to_string() });
            run.task = Some(*done);
            run.atomic = true;
            run.mark = true;
            runs.push(run);
        }
        What::Math(tex, _) => {
            let mut run = Run::new(rel, source, Look::default());
            run.conceal = Some(Conceal { zone: (rel, b.rel(end)), instead: String::new() });
            run.maths = Some(tex.clone());
            run.atomic = true;
            run.mark = true;
            runs.push(run);
        }
        What::Image(_, alt) => {
            let mut run = Run::new(rel, source, Look::default());
            run.conceal = Some(Conceal { zone: (rel, b.rel(end)), instead: format!("[image: {alt}]") });
            run.atomic = true;
            run.mark = true;
            runs.push(run);
        }
    }
}

/// The runs of a box of code. Its fences and the line breaks beside them are markup, hidden unless the caret is in it.
fn code_runs(b: &Builder, segs: &[Seg], end_byte: usize, runs: &mut Vec<Run>) {
    // First as pieces of source with what each is.
    let mut pieces: Vec<(usize, usize, Piece)> = Vec::new();
    let mut cursor = b.byte;
    let add_gap = |pieces: &mut Vec<(usize, usize, Piece)>, from: usize, to: usize| {
        let mut at = from;
        for part in b.src.text[from..to].split_inclusive('\n') {
            let body = part.trim_end_matches('\n');
            if !body.is_empty() {
                pieces.push((at, at + body.len(), Piece::Mark));
            }
            if part.ends_with('\n') {
                pieces.push((at + body.len(), at + part.len(), Piece::Newline));
            }
            at += part.len();
        }
    };
    for seg in segs {
        let start = seg.start.max(cursor);
        if seg.end <= start || start >= end_byte {
            continue;
        }
        add_gap(&mut pieces, cursor, start);
        let end = seg.end.min(end_byte);
        let text = &b.src.text[start..end];
        let body = text.trim_end_matches('\n');
        if !body.is_empty() {
            pieces.push((start, start + body.len(), Piece::Content));
        }
        for at in 0..text.len() - body.len() {
            pieces.push((start + body.len() + at, start + body.len() + at + 1, Piece::Newline));
        }
        cursor = end;
    }
    add_gap(&mut pieces, cursor, end_byte);

    // A line of nothing but marks is a fence's (or the marks of a quote round an empty line); the line break next to
    // one goes with it, so a hidden fence leaves no empty row. A line break between two lines of code stays.
    let mut fence_line: Vec<bool> = Vec::new();
    let (mut marks, mut others) = (0, 0);
    for (_, _, piece) in &pieces {
        match piece {
            Piece::Newline => {
                fence_line.push(marks > 0 && others == 0);
                (marks, others) = (0, 0);
            }
            Piece::Mark => marks += 1,
            Piece::Content => others += 1,
        }
    }
    fence_line.push(marks > 0 && others == 0);
    let mut newlines = 0;
    for (from, to, piece) in &pieces {
        let rel = b.rel(*from);
        let text = &b.src.text[*from..*to];
        let marked = match piece {
            Piece::Mark => true,
            Piece::Content => false,
            Piece::Newline => {
                let marked = fence_line[newlines] || fence_line.get(newlines + 1).copied().unwrap_or(false);
                newlines += 1;
                marked
            }
        };
        if marked {
            mark_run(runs, rel, text, b.zone, false, "");
        } else {
            let mut template = Run::new(rel, "", Look { mono: true, ..Look::default() });
            template.content = true;
            push_text(runs, rel, text, &template);
        }
    }
}

/// Whether a line is nothing but spaces and the marks of an empty quote.
fn is_blank_like(line: &str) -> bool {
    line.chars().all(|c| c.is_whitespace() || c == '>')
}

/// The lines as blocks, and which block each line is in. `folder_picture` says whether pictures beside the file can
/// be shown (the file has a place on disk).
pub fn parse(lines: &[Arc<str>], folder_picture: bool) -> Parsed {
    parse_inner(lines, folder_picture, true)
}

fn parse_inner(lines: &[Arc<str>], folder_picture: bool, front_matter: bool) -> Parsed {
    let src = Source::new(lines);
    let count = lines.len();
    let mut blocks: Vec<RichBlock> = Vec::new();

    // Settings at the top of a file.
    let mut start_line = 0;
    if front_matter
        && count >= 2
        && lines[0].trim_end() == "---"
        && let Some(end) = (1..count).find(|line| matches!(lines[*line].trim_end(), "---" | "..."))
    {
        let text = &src.text[0..src.line_end(end)];
        let template = Run::new(0, "", Look { mono: true, ..Look::default() });
        let mut runs = Vec::new();
        push_text(&mut runs, 0, text, &template);
        blocks.push(RichBlock::new(BlockKind::Front, 0, end, runs).seal());
        start_line = end + 1;
    }
    let base = if start_line < count { src.line_starts[start_line] } else { src.text.len() };
    let mut leaves = if start_line < count { walk(&src.text[base..], base) } else { Vec::new() };
    leaves.sort_by_key(|leaf| leaf.start);

    // Each leaf's lines, never a line twice.
    let mut next_free = start_line;
    let mut made: Vec<RichBlock> = Vec::new();
    for leaf in &leaves {
        let first = src.line_of(leaf.start).max(next_free);
        let last_byte = if leaf.end > leaf.start { leaf.end - 1 } else { leaf.start };
        let last = src.line_of(last_byte).max(src.line_of(leaf.start));
        if last < first || first >= count {
            continue;
        }
        let last = last.min(count - 1);
        // The part of a leaf that was cut off by an earlier one is dropped from what's read.
        made.push(leaf_to_block(&src, leaf, first, last, folder_picture));
        next_free = last + 1;
    }

    // Lines that no leaf has: empty ones, and anything the parser used without drawing (a link's definition).
    let mut all: Vec<RichBlock> = Vec::new();
    let mut line = start_line;
    let mut made = made.into_iter().peekable();
    while line < count {
        if let Some(block) = made.next_if(|block| block.first_line == line) {
            line = block.last_line + 1;
            all.push(block);
            continue;
        }
        let until = made.peek().map_or(count, |block| block.first_line);
        if is_blank_like(&lines[line]) {
            let mut run = Run::new(0, &lines[line], Look::default());
            run.conceal = Some(Conceal { zone: (0, run.end), instead: String::new() });
            run.mark = true;
            let mut runs = Vec::new();
            push_text(&mut runs, 0, &lines[line], &run);
            all.push(RichBlock::new(BlockKind::Blank, line, line, runs).seal());
            line += 1;
        } else {
            let mut last = line;
            while last + 1 < until && !is_blank_like(&lines[last + 1]) {
                last += 1;
            }
            let text = &src.text[src.line_starts[line]..src.line_end(last)];
            let template = Run::new(0, "", Look { mono: true, ..Look::default() });
            let mut runs = Vec::new();
            push_text(&mut runs, 0, text, &template);
            all.push(RichBlock::new(BlockKind::Raw, line, last, runs).seal());
            line = last + 1;
        }
    }
    blocks.extend(all);
    let mut line_block = vec![0; count];
    for (number, block) in blocks.iter().enumerate() {
        for slot in &mut line_block[block.first_line..=block.last_line.min(count - 1)] {
            *slot = number;
        }
    }
    Parsed { blocks, line_block }
}

// ---------------------------------------------------------------------------------------------------------------
// Reading again only where the text changed

/// Files shorter than this are simply read again whole after an edit, which is quick.
pub const WHOLE_FILE_BELOW: usize = 1500;

/// Whether a line is one that can change how the lines round it, or those far from it, are read: a fence, a formula
/// block, a comment, a web page's tag, a definition of a link or note.
fn risky(line: &str) -> bool {
    let trimmed = line.trim_start();
    line.contains("```") || line.contains("~~~") || line.contains("$$") || line.contains("<!--") || trimmed.starts_with('<') || (trimmed.starts_with('[') && (line.contains("]:") || line.contains("[^")))
}

/// Whether a block is the start of something at the top level of the page, after a blank line: a place the reading of
/// the text can start from without needing to know what was before it.
fn starts_afresh(blocks: &[RichBlock], number: usize) -> bool {
    let block = &blocks[number];
    let plain = block.indent == 0 && block.quote == 0 && !matches!(block.kind, BlockKind::Blank | BlockKind::Rule | BlockKind::Front);
    plain && (number == 0 || matches!(blocks[number - 1].kind, BlockKind::Blank))
}

/// The blocks of the text after an edit, made by reading again only what's round the edit and keeping the blocks
/// either side, which are as they were (moved up or down the page if lines came or went). Gives None when the edit is
/// one that might change how the rest is read (it touches a fence, a definition, the settings at the top), or the
/// file is small enough to be read again whole: the caller then does that.
pub fn reparse(old: Parsed, old_lines: &[Arc<str>], new_lines: &[Arc<str>], folder_picture: bool) -> Option<Parsed> {
    let (old_n, new_n) = (old_lines.len(), new_lines.len());
    if new_n < WHOLE_FILE_BELOW || old_n < WHOLE_FILE_BELOW || old.blocks.is_empty() || old.line_block.len() != old_n {
        return None;
    }
    let same = |a: &Arc<str>, b: &Arc<str>| Arc::ptr_eq(a, b) || **a == **b;
    let most = old_n.min(new_n);
    let prefix = (0..most).take_while(|n| same(&old_lines[*n], &new_lines[*n])).count();
    if prefix == old_n && prefix == new_n {
        return Some(old);
    }
    let suffix = (0..most - prefix).take_while(|n| same(&old_lines[old_n - 1 - n], &new_lines[new_n - 1 - n])).count();
    let (old_end, new_end) = (old_n - suffix, new_n - suffix);
    // Anything that could change how the rest is read, in what went or what came.
    if old_lines[prefix..old_end].iter().chain(&new_lines[prefix..new_end]).any(|line| risky(line)) {
        return None;
    }
    if old.blocks[0].kind == BlockKind::Front && prefix <= old.blocks[0].last_line + 1 || prefix == 0 && new_lines[0].trim_end() == "---" {
        return None;
    }
    if old.blocks.iter().any(|block| matches!(block.kind, BlockKind::Raw) && block.runs.first().is_some_and(|run| run.text.starts_with('[') && run.text.contains("]:"))) {
        return None;
    }

    // The blocks to read again: from the one before the one the edit starts in, to the one after the one it ends in.
    let first = old.line_block[prefix.min(old_n - 1)];
    let last = old.line_block[old_end.max(prefix + 1).min(old_n) - 1];
    // Two places to start from back, and two to stop at on, so that blocks the edit joins to or splits from are read too.
    let mut from = first;
    let mut seen = 0;
    loop {
        if starts_afresh(&old.blocks, from) {
            seen += 1;
            if seen == 2 {
                break;
            }
        }
        if from == 0 {
            break;
        }
        from -= 1;
    }
    if old.blocks[from].kind == BlockKind::Front {
        from += 1;
    }
    let mut to = last + 1;
    seen = 0;
    while to < old.blocks.len() {
        if starts_afresh(&old.blocks, to) {
            seen += 1;
            if seen == 2 {
                break;
            }
        }
        to += 1;
    }
    if from >= old.blocks.len() || from > first {
        return None;
    }
    let start_line = old.blocks[from].first_line;
    let old_stop = old.blocks.get(to).map_or(old_n, |block| block.first_line);
    let new_stop = old_stop + new_n - old_n;
    if old_stop < old_end || new_stop < new_end || new_stop > new_n {
        return None;
    }

    let window = parse_inner(&new_lines[start_line..new_stop], folder_picture, false);
    let (mut blocks, line_block_old) = (old.blocks, old.line_block);
    let tail: Vec<RichBlock> = blocks.split_off(to);
    blocks.truncate(from);
    let moved_blocks = window.blocks.len() as isize - (to - from) as isize;
    let moved_lines = new_n as isize - old_n as isize;
    let kept_before = blocks.len();
    for mut block in window.blocks {
        block.first_line += start_line;
        block.last_line += start_line;
        blocks.push(block);
    }
    for mut block in tail {
        block.first_line = (block.first_line as isize + moved_lines) as usize;
        block.last_line = (block.last_line as isize + moved_lines) as usize;
        blocks.push(block);
    }
    let mut line_block = Vec::with_capacity(new_n);
    line_block.extend_from_slice(&line_block_old[..start_line]);
    line_block.extend(window.line_block.iter().map(|n| n + kept_before));
    line_block.extend(line_block_old[old_stop..].iter().map(|n| (*n as isize + moved_blocks) as usize));
    debug_assert_eq!(line_block.len(), new_n);
    Some(Parsed { blocks, line_block })
}

// ---------------------------------------------------------------------------------------------------------------
// Places

/// A place in a block's source (characters from its start) as a line and a character along it.
pub fn place_of(buffer: &TextBuffer, block: &RichBlock, mut rel: usize) -> (usize, usize) {
    for line in block.first_line..=block.last_line {
        let length = buffer.line(line).chars().count();
        if rel <= length || line == block.last_line {
            return (line, rel.min(length));
        }
        rel -= length + 1;
    }
    (block.last_line, 0)
}

/// A line and character as characters into a block's source, clamped to the block.
pub fn rel_of(buffer: &TextBuffer, block: &RichBlock, line: usize, col: usize) -> usize {
    if line < block.first_line {
        return 0;
    }
    if line > block.last_line {
        return block.len();
    }
    let before: usize = (block.first_line..line).map(|l| buffer.line(l).chars().count() + 1).sum();
    before + col.min(buffer.line(line).chars().count())
}

/// The stretch of a block a selection is in or against, as characters into its source. The selection is given as the
/// lower and higher of its two ends.
pub fn touched(buffer: &TextBuffer, block: &RichBlock, low: (usize, usize), high: (usize, usize)) -> Option<(usize, usize)> {
    if high.0 < block.first_line || low.0 > block.last_line {
        return None;
    }
    Some((rel_of(buffer, block, low.0, low.1), rel_of(buffer, block, high.0, high.1)))
}

/// The two ends of the selection, the lower first, as a line and character each.
pub fn selection_ends(buffer: &TextBuffer) -> ((usize, usize), (usize, usize)) {
    let (anchor, caret) = (buffer.anchor_char_position(), buffer.caret_char_position());
    if anchor <= caret { (anchor, caret) } else { (caret, anchor) }
}

// ---------------------------------------------------------------------------------------------------------------
// Lines and their prefixes

/// What a line starts with: quote marks, indentation, a list marker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prefix {
    pub quote: String,
    pub indent: String,
    pub list: Option<ListKind>,
    /// The marker and the space after it, with a task's box.
    pub marker: String,
    /// How many characters of the line the quote, indent and marker are.
    pub length: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    Bullet,
    Numbered,
    Task,
}

pub fn prefix_of(line: &str) -> Prefix {
    let mut rest = line;
    let mut quote = String::new();
    loop {
        let trimmed = rest.trim_start_matches([' ', '\t']);
        if let Some(after) = trimmed.strip_prefix('>') {
            let used = rest.len() - after.len();
            quote.push_str(&rest[..used]);
            rest = after;
            if let Some(after) = rest.strip_prefix(' ') {
                quote.push(' ');
                rest = after;
            }
        } else {
            break;
        }
    }
    let indent: String = rest.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let after_indent = &rest[indent.len()..];
    let mut list = None;
    let mut marker = String::new();
    let marker_len = if after_indent.starts_with(['-', '*', '+']) {
        Some(1)
    } else {
        let digits = after_indent.chars().take_while(char::is_ascii_digit).count();
        (digits > 0 && digits <= 9 && after_indent[digits..].starts_with(['.', ')'])).then_some(digits + 1)
    };
    if let Some(length) = marker_len {
        let after = &after_indent[length..];
        if after.is_empty() || after.starts_with(' ') {
            let numbered = !after_indent.starts_with(['-', '*', '+']);
            list = Some(if numbered { ListKind::Numbered } else { ListKind::Bullet });
            marker = after_indent[..length].to_string();
            let mut after = after;
            if let Some(rest) = after.strip_prefix(' ') {
                marker.push(' ');
                after = rest;
            }
            if !numbered {
                for task in ["[ ] ", "[x] ", "[X] "] {
                    if after.starts_with(task) {
                        marker.push_str(task);
                        list = Some(ListKind::Task);
                        break;
                    }
                }
            }
        }
    }
    let length = quote.chars().count() + indent.chars().count() + marker.chars().count();
    Prefix { quote, indent, list, marker, length }
}

/// How many characters of a heading mark start a line (`## `), or 0.
pub fn heading_prefix(line: &str) -> (usize, usize) {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&hashes) && (line.chars().nth(hashes) == Some(' ') || line.chars().count() == hashes) {
        (hashes, if line.chars().nth(hashes) == Some(' ') { hashes + 1 } else { hashes })
    } else {
        (0, 0)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Edits

/// Makes some edits to a block's text, as one step to undo, and puts the selection at two places in the block as it is
/// afterwards. Places are characters into the block, and the edits are given as they stand before any is made.
fn edit_block(buffer: &mut TextBuffer, block: &RichBlock, edits: &[(usize, usize, String)], anchor: usize, caret: usize) {
    let mut sorted: Vec<&(usize, usize, String)> = edits.iter().collect();
    // From the end, so each edit leaves the places of the ones before it as they were.
    sorted.sort_by_key(|edit| std::cmp::Reverse(edit.0));
    let places: Vec<((usize, usize), (usize, usize))> = sorted.iter().map(|edit| (place_of(buffer, block, edit.0), place_of(buffer, block, edit.1))).collect();
    buffer.begin_undo_group(false);
    for (edit, (from, to)) in sorted.iter().zip(places) {
        buffer.replace_text_span(from, to, &edit.2);
    }
    buffer.end_undo_group();
    // Only the text of the lines changed, not how many there are.
    let (a, c) = (place_of(buffer, block, anchor), place_of(buffer, block, caret));
    buffer.select_chars(a, c);
}

/// Where a place goes once some of the text is taken out or put in.
fn shifted(edits: &[(usize, usize, String)], place: usize) -> usize {
    let mut place = place as isize;
    for (from, to, text) in edits {
        let (from, to) = (*from as isize, *to as isize);
        let added = text.chars().count() as isize;
        if place >= to {
            place += added - (to - from);
        } else if place > from {
            place = from + added.min(place - from);
        }
    }
    place.max(0) as usize
}

/// Wraps what's selected in marks, or takes them off again. With nothing selected, a pair of marks goes in with the
/// caret between them, or the marks round the caret come off.
pub fn toggle_format(buffer: &mut TextBuffer, block: &RichBlock, format: Format) {
    let mark = match format {
        Format::Bold => "**",
        Format::Italic => "*",
        Format::Strike => "~~",
        Format::Code => "`",
        Format::Link => return,
    };
    let (anchor, caret) = (buffer.anchor_char_position(), buffer.caret_char_position());
    let (a, c) = (rel_of(buffer, block, anchor.0, anchor.1), rel_of(buffer, block, caret.0, caret.1));
    let (from, to) = (a.min(c), a.max(c));
    let whole: String = (block.first_line..=block.last_line).map(|l| buffer.line(l).to_string()).collect::<Vec<_>>().join("\n");
    let chars: Vec<char> = whole.chars().collect();
    let mark_chars: Vec<char> = mark.chars().collect();
    let width = mark_chars.len();
    let taken_off = |buffer: &mut TextBuffer, edits: Vec<(usize, usize, String)>| {
        let (na, nc) = (shifted(&edits, a), shifted(&edits, c));
        edit_block(buffer, block, &edits, na, nc);
    };
    // Inside a span of this format: take its marks off.
    if let Some(span) = block.spans.iter().rev().find(|span| span.format == format && span.start <= from && to <= span.end && span.open > 0 && span.close > 0).copied() {
        taken_off(buffer, vec![(span.end - span.close, span.end, String::new()), (span.start, span.start + span.open, String::new())]);
        return;
    }
    // Marks just outside the selection, or at its ends.
    if from < to && from >= width && chars.get(from - width..from) == Some(&mark_chars[..]) && chars.get(to..to + width) == Some(&mark_chars[..]) {
        taken_off(buffer, vec![(to, to + width, String::new()), (from - width, from, String::new())]);
        return;
    }
    if to - from >= 2 * width && chars[from..from + width] == mark_chars[..] && chars[to - width..to] == mark_chars[..] {
        taken_off(buffer, vec![(to - width, to, String::new()), (from, from + width, String::new())]);
        return;
    }
    // Otherwise put them round it, keeping what was selected selected.
    let edits = vec![(to, to, mark.to_string()), (from, from, mark.to_string())];
    edit_block(buffer, block, &edits, a + width, c + width);
}

/// Makes a link: the selected words in brackets, an address to be typed in after them.
pub fn make_link(buffer: &mut TextBuffer, block: &RichBlock, picture: bool) {
    let (anchor, caret) = (buffer.anchor_char_position(), buffer.caret_char_position());
    let (a, c) = (rel_of(buffer, block, anchor.0, anchor.1), rel_of(buffer, block, caret.0, caret.1));
    let (from, to) = (a.min(c), a.max(c));
    let open = if picture { "![" } else { "[" };
    let width = open.chars().count();
    let edits = vec![(to, to, "]()".to_string()), (from, from, open.to_string())];
    // The caret goes in the address when there are words, in the brackets when there aren't.
    let target = if from == to { from + width } else { to + width + 2 };
    edit_block(buffer, block, &edits, target, target);
}

/// Whether some words are an address on the internet (or a mail address), as they'd be pasted.
pub fn is_address(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && !text.chars().any(char::is_whitespace) && ["http://", "https://", "ftp://", "mailto:"].iter().any(|scheme| text.len() > scheme.len() && text[..scheme.len()].eq_ignore_ascii_case(scheme))
}

/// Makes a link to an address: the selected words in brackets and the address after them in brackets. With nothing
/// selected the brackets are empty, with the caret between them for the words. With no address the caret goes in
/// its brackets, to be typed (the quick way, which a Picture button uses).
pub fn make_link_to(buffer: &mut TextBuffer, block: &RichBlock, picture: bool, address: &str) {
    if address.is_empty() {
        make_link(buffer, block, picture);
        return;
    }
    let (anchor, caret) = (buffer.anchor_char_position(), buffer.caret_char_position());
    let (a, c) = (rel_of(buffer, block, anchor.0, anchor.1), rel_of(buffer, block, caret.0, caret.1));
    let (from, to) = (a.min(c), a.max(c));
    let open = if picture { "![" } else { "[" };
    let width = open.chars().count();
    let edits = vec![(to, to, format!("]({address})")), (from, from, open.to_string())];
    // After the whole link when there are words, in the brackets for them when there aren't.
    let target = if from == to { from + width } else { to + width + 2 + address.chars().count() + 1 };
    edit_block(buffer, block, &edits, target, target);
}

/// Makes the selected address a link as it stands, between `<` and `>`.
pub fn make_autolink(buffer: &mut TextBuffer, block: &RichBlock) {
    let (anchor, caret) = (buffer.anchor_char_position(), buffer.caret_char_position());
    let (a, c) = (rel_of(buffer, block, anchor.0, anchor.1), rel_of(buffer, block, caret.0, caret.1));
    let (from, to) = (a.min(c), a.max(c));
    let edits = vec![(to, to, ">".to_string()), (from, from, "<".to_string())];
    edit_block(buffer, block, &edits, to + 2, to + 2);
}

/// Sets the level of the heading on the caret's line (0 for an ordinary paragraph).
pub fn set_heading(buffer: &mut TextBuffer, level: u8) {
    let line = buffer.caret_line;
    let text = buffer.line(line).to_string();
    let (_, old) = heading_prefix(&text);
    let prefix = if level == 0 { String::new() } else { format!("{} ", "#".repeat(level as usize)) };
    let chars: Vec<char> = text.chars().collect();
    let new_text = format!("{prefix}{}", chars[old..].iter().collect::<String>());
    let (anchor, caret) = (buffer.anchor_char_position(), buffer.caret_char_position());
    let delta = prefix.chars().count() as isize - old as isize;
    if new_text == text {
        return;
    }
    buffer.replace_lines(line, line, vec![new_text]);
    let new_prefix = prefix.chars().count();
    let fix = |(l, col): (usize, usize)| (l, if l != line { col } else if col >= old { (col as isize + delta) as usize } else { col.min(new_prefix) });
    buffer.select_chars(fix(anchor), fix(caret));
}

/// The lines a list or quote change is to be made on: the selection's, or the caret's.
fn rows_of_selection(buffer: &TextBuffer) -> (usize, usize) {
    let (a, c) = (buffer.anchor_char_position(), buffer.caret_char_position());
    let (top, bottom) = (a.0.min(c.0), a.0.max(c.0));
    // A selection that ends at the start of a line leaves that line out.
    if bottom > top && (if c.0 > a.0 { c.1 } else { a.1 }) == 0 { (top, bottom - 1) } else { (top, bottom) }
}

fn change_rows(buffer: &mut TextBuffer, top: usize, bottom: usize, change: impl Fn(usize, &str) -> (String, isize)) {
    let (anchor, caret) = (buffer.anchor_char_position(), buffer.caret_char_position());
    let mut rows = Vec::new();
    let mut deltas = Vec::new();
    for (number, line) in (top..=bottom).enumerate() {
        let text = buffer.line(line).to_string();
        let (new, delta) = change(number, &text);
        rows.push(new);
        deltas.push(delta);
    }
    if !buffer.replace_lines(top, bottom, rows) {
        return;
    }
    let fix = |(l, col): (usize, usize)| (l, if (top..=bottom).contains(&l) { (col as isize + deltas[l - top]).max(0) as usize } else { col });
    buffer.select_chars(fix(anchor), fix(caret));
}

/// Makes the lines a list of this kind, or takes the list marks off if they all are already.
pub fn toggle_list(buffer: &mut TextBuffer, kind: ListKind) {
    let (top, bottom) = rows_of_selection(buffer);
    let prefixes: Vec<Prefix> = (top..=bottom).map(|line| prefix_of(&buffer.line(line))).collect();
    let texts: Vec<String> = (top..=bottom).map(|line| buffer.line(line).to_string()).collect();
    let working: Vec<usize> = (0..texts.len()).filter(|n| !texts[*n].trim().is_empty() || texts.len() == 1).collect();
    let all_so = !working.is_empty() && working.iter().all(|n| prefixes[*n].list == Some(kind));
    let numbers: Vec<usize> = {
        let mut next = 0;
        (0..texts.len()).map(|n| if working.contains(&n) { next += 1; next } else { 0 }).collect()
    };
    change_rows(buffer, top, bottom, |number, text| {
        if !working.contains(&number) {
            return (text.to_string(), 0);
        }
        let prefix = &prefixes[number];
        let chars: Vec<char> = text.chars().collect();
        let rest: String = chars[prefix.length..].iter().collect();
        let old_marker = prefix.marker.chars().count();
        let marker = if all_so {
            String::new()
        } else {
            match kind {
                ListKind::Bullet => "- ".to_string(),
                ListKind::Numbered => format!("{}. ", numbers[number]),
                ListKind::Task => "- [ ] ".to_string(),
            }
        };
        let delta = marker.chars().count() as isize - old_marker as isize;
        (format!("{}{}{marker}{rest}", prefix.quote, prefix.indent), delta)
    });
}

/// Puts a quote mark on each line, or takes one off if they all have one.
pub fn toggle_quote(buffer: &mut TextBuffer) {
    let (top, bottom) = rows_of_selection(buffer);
    let texts: Vec<String> = (top..=bottom).map(|line| buffer.line(line).to_string()).collect();
    let working: Vec<bool> = texts.iter().map(|text| !text.trim().is_empty() || texts.len() == 1).collect();
    let all_so = working.iter().zip(&texts).filter(|(w, _)| **w).all(|(_, text)| text.trim_start().starts_with('>'));
    change_rows(buffer, top, bottom, |number, text| {
        if !working[number] {
            return (text.to_string(), 0);
        }
        if all_so {
            let trimmed = text.trim_start();
            let lead = text.len() - trimmed.len();
            let after = trimmed.strip_prefix('>').unwrap_or(trimmed);
            let removed = 1 + usize::from(after.starts_with(' '));
            let after = after.strip_prefix(' ').unwrap_or(after);
            (format!("{}{after}", &text[..lead]), -(removed as isize))
        } else {
            (format!("> {text}"), 2)
        }
    });
}

/// Puts the lines in a fenced box, or if the caret is in one, takes its fences off. The caret ends at the end of the
/// opening fence, to say what language it is.
pub fn toggle_code_block(buffer: &mut TextBuffer, block: Option<&RichBlock>) {
    if let Some(block) = block.filter(|block| matches!(block.kind, BlockKind::Code(_))) {
        let first = buffer.line(block.first_line).to_string();
        let last = buffer.line(block.last_line).to_string();
        let fenced = first.trim_start().starts_with("```") || first.trim_start().starts_with("~~~");
        if fenced && block.last_line > block.first_line {
            let closing = last.trim_start().starts_with("```") || last.trim_start().starts_with("~~~");
            let mut rows = buffer.rows_text(block.first_line, block.last_line);
            if closing {
                rows.pop();
            }
            rows.remove(0);
            let caret = buffer.caret_line.clamp(block.first_line + 1, block.last_line + 1).saturating_sub(1).min(block.first_line + rows.len().saturating_sub(1));
            if rows.is_empty() {
                rows.push(String::new());
            }
            buffer.replace_lines(block.first_line, block.last_line, rows);
            buffer.move_caret_to_char(caret, 0);
            return;
        }
    }
    let (top, bottom) = match block {
        Some(block) if !buffer.has_selection() && matches!(block.kind, BlockKind::Text { heading: 0 }) => (block.first_line, block.last_line),
        _ => rows_of_selection(buffer),
    };
    let mut rows = buffer.rows_text(top, bottom);
    rows.insert(0, "```".to_string());
    rows.push("```".to_string());
    buffer.replace_lines(top, bottom, rows);
    buffer.move_caret_to_char(top, 3);
}

/// Puts some lines in after the caret's line, with a blank line between if that has text on it. The caret goes to
/// the end of what was put in.
pub fn insert_after_line(buffer: &mut TextBuffer, rows: &[&str]) {
    let line = buffer.caret_line;
    let current = buffer.line(line).to_string();
    let end = current.chars().count();
    let (text, lines_added) = if current.trim().is_empty() { (rows.join("\n"), rows.len() - 1) } else { (format!("\n\n{}", rows.join("\n")), rows.len() + 1) };
    let from = if current.trim().is_empty() { (line, 0) } else { (line, end) };
    let to = (line, end);
    buffer.replace_text_span(from, to, &text);
    let last = line + lines_added;
    let length = buffer.line(last).chars().count();
    buffer.move_caret_to_char(last, length);
}

pub const TABLE: [&str; 4] = ["| Heading | Heading | Heading |", "| --- | --- | --- |", "|  |  |  |", "|  |  |  |"];

pub fn insert_table(buffer: &mut TextBuffer) {
    insert_after_line(buffer, &TABLE);
    // The caret goes in the first cell of the first row, which is where typing starts.
    let line = buffer.caret_line - 1;
    buffer.move_caret_to_char(line, 2);
}

pub fn insert_rule(buffer: &mut TextBuffer) {
    insert_after_line(buffer, &["---"]);
}

/// Enter: a list item carries on, a quote carries on, an empty one ends; in a box of code the line keeps its indent.
pub fn enter(buffer: &mut TextBuffer, in_code: bool) {
    if in_code {
        let was = std::mem::replace(&mut buffer.markdown, false);
        buffer.new_line();
        buffer.markdown = was;
        return;
    }
    let line = buffer.line(buffer.caret_line).to_string();
    let (_, col) = buffer.caret_char_position();
    let prefix = prefix_of(&line);
    let at_end = col >= line.chars().count();
    if !buffer.has_selection() && prefix.list.is_none() && !prefix.quote.is_empty() && at_end {
        let marks: String = prefix.quote.chars().filter(|c| !c.is_whitespace()).collect();
        let rest: String = line.chars().skip(prefix.length).collect();
        if rest.trim().is_empty() {
            // An empty line in a quote ends it.
            let at = buffer.caret_line;
            buffer.replace_lines(at, at, vec![String::new()]);
            buffer.move_caret_to_char(at, 0);
        } else {
            buffer.new_line();
            buffer.type_text(&format!("{marks} "));
        }
        return;
    }
    buffer.new_line();
}

/// Shift+Enter: a line break inside the paragraph or the list item, kept lined up under its text.
pub fn soft_enter(buffer: &mut TextBuffer) {
    let line = buffer.line(buffer.caret_line).to_string();
    let prefix = prefix_of(&line);
    // A task's box isn't part of how far in the item's text goes.
    let marker = if prefix.list == Some(ListKind::Task) { 2 } else { prefix.marker.chars().count() };
    buffer.type_text(&format!("  \n{}{}", prefix.quote, " ".repeat(prefix.indent.chars().count() + marker)));
}

/// Tab in a list item steps it in, and Shift+Tab out. False if the line isn't a list item, so Tab does what it does.
pub fn tab_in_list(buffer: &mut TextBuffer, shift: bool) -> bool {
    if buffer.has_selection() {
        return false;
    }
    let line = buffer.caret_line;
    let text = buffer.line(line).to_string();
    let prefix = prefix_of(&text);
    if prefix.list.is_none() {
        return false;
    }
    let step = if prefix.list == Some(ListKind::Numbered) { prefix.marker.chars().count().max(2) } else { 2 };
    let (_, col) = buffer.caret_char_position();
    let at = prefix.quote.len();
    let (new_text, delta) = if shift {
        let rest = &text[at..];
        let removed = if rest.starts_with('\t') { 1 } else { rest.chars().take(step).take_while(|c| *c == ' ').count() };
        if removed == 0 {
            return true;
        }
        (format!("{}{}", &text[..at], &rest[removed..]), -(removed as isize))
    } else {
        (format!("{}{}{}", &text[..at], " ".repeat(step), &text[at..]), step as isize)
    };
    buffer.replace_lines(line, line, vec![new_text]);
    buffer.move_caret_to_char(line, (col as isize + delta).max(0) as usize);
    true
}

/// Backspace just after a mark at the start of a line (`## `, `- `, `> `) takes the whole mark off. False if it isn't.
pub fn backspace_mark(buffer: &mut TextBuffer) -> bool {
    if buffer.has_selection() {
        return false;
    }
    let line = buffer.caret_line;
    let text = buffer.line(line).to_string();
    let (_, col) = buffer.caret_char_position();
    let prefix = prefix_of(&text);
    let (hashes, heading) = heading_prefix(&text);
    let mark = if hashes > 0 { heading } else { prefix.length };
    if mark == 0 || col != mark {
        return false;
    }
    let chars: Vec<char> = text.chars().collect();
    let kept = if hashes > 0 { String::new() } else if prefix.list.is_some() { format!("{}{}", prefix.quote, prefix.indent) } else { String::new() };
    let new_text = format!("{kept}{}", chars[mark..].iter().collect::<String>());
    let at = kept.chars().count();
    buffer.replace_lines(line, line, vec![new_text]);
    buffer.move_caret_to_char(line, at);
    true
}

/// What the bar shows at the caret.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BarState {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: bool,
    pub heading: u8,
    pub list: Option<ListKind>,
    pub quote: bool,
    pub code_block: bool,
}

pub fn bar_state(buffer: &TextBuffer, block: Option<&RichBlock>) -> BarState {
    let Some(block) = block else {
        return BarState::default();
    };
    let (line, col) = buffer.caret_char_position();
    let at = rel_of(buffer, block, line, col);
    let formats = block.formats_at(at);
    BarState {
        bold: formats.contains(&Format::Bold),
        italic: formats.contains(&Format::Italic),
        strike: formats.contains(&Format::Strike),
        code: formats.contains(&Format::Code),
        link: formats.contains(&Format::Link),
        heading: match block.kind {
            BlockKind::Text { heading } => heading,
            _ => 0,
        },
        list: prefix_of(&buffer.line(line)).list,
        quote: block.quote > 0 || buffer.line(line).trim_start().starts_with('>'),
        code_block: matches!(block.kind, BlockKind::Code(_)),
    }
}

/// A file with every kind of block in it, for the tests of here and of the view.
#[cfg(test)]
pub(crate) const SAMPLE: &str = "---\ntitle: A test\ntags: [a, b]\n---\n\n# Heading one\n\nA paragraph with **bold**, *italic*, ~~struck~~ and `code`, a [link](https://example.org \"title\") and an <https://example.org> address.\nIt goes over two lines, and has a hard break  \nhere and\\\nthere.\n\nSetext heading\n==============\n\nAnother\n-------\n\n> A quote\n> over two lines\n>\n> > nested\n\n- one\n- two\n  - nested with *emphasis*\n  - another\n\n    continued in the item\n- [ ] a task\n- [x] done\n\n1. first\n2. second\n3. third\n\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n\n~~~\ntilde fence\n~~~\n\n    indented code\n    more\n\n| A | B |\n|---|:-:|\n| 1 | 2 |\n\n<div class=\"x\">\n  html\n</div>\n\n---\n\n![A picture](pic.png)\n\nTabs\tin\ttext\t and trailing spaces   \n\nA footnote[^1] and [a reference][ref].\n\n[^1]: The note.\n\n[ref]: https://example.org\n\n> - quoted list\n> - second\n\n&amp; and \\* escapes\n\n```\nunclosed fence\n";

/// The file above with the things of stage 2 added: tables with padding and escaped pipes, Mermaid, formulas of both
/// kinds (one that isn't understood), and pictures from the internet.
#[cfg(test)]
pub(crate) fn sample_two() -> String {
    // Put in before the sample's last lines, which are a fence that's never closed.
    let head = SAMPLE.strip_suffix("```\nunclosed fence\n").expect("the sample ends with an unclosed fence");
    format!("{head}| Name  | Age |\n| ----- | --- |\n| Alice | 30  |\n\n| a \\| b | c |\n|---|:-:|\n| `x` | y |\n\n```mermaid\ngraph TD\n  A[Start] --> B[End]\n```\n\nInline $x^2 + y_1$ and $a < b$ here; unknown $\\foo{{x}}$.\n\n$$\n\\sum_{{i=1}}^{{n}} \\frac{{1}}{{i}}\n$$\n\n$$\\int_0^1 x\\,dx$$\n\n![Far](https://example.org/a.png)\n\n![Local](pic.png)\n\nPrice is $5 and $6 in text.\n\n```\nunclosed fence\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rich_view::{layout, Laid};

    fn lines_of(text: &str) -> Vec<Arc<str>> {
        text.split('\n').map(Arc::from).collect()
    }


    #[test]
    fn every_line_is_in_one_block_and_the_runs_are_the_text() {
        let lines = lines_of(SAMPLE);
        for pictures in [false, true] {
            let parsed = parse(&lines, pictures);
            let mut next = 0;
            for (number, block) in parsed.blocks.iter().enumerate() {
                assert_eq!(block.first_line, next, "block {number} ({:?}) should start where the last ended", block.kind);
                assert!(block.last_line >= block.first_line);
                let source: Vec<String> = (block.first_line..=block.last_line).map(|l| lines[l].to_string()).collect();
                let source = source.join("\n");
                let runs: String = block.runs.iter().map(|run| run.text.as_str()).collect();
                assert_eq!(runs, source, "block {number} ({:?})", block.kind);
                let mut at = 0;
                for run in &block.runs {
                    assert_eq!(run.start, at, "runs join up in block {number}");
                    assert_eq!(run.end - run.start, run.text.chars().count());
                    at = run.end;
                }
                assert_eq!(at, source.chars().count());
                next = block.last_line + 1;
            }
            assert_eq!(next, lines.len(), "every line is in a block");
            for (line, number) in parsed.line_block.iter().enumerate() {
                assert!(parsed.blocks[*number].first_line <= line && line <= parsed.blocks[*number].last_line);
            }
        }
    }

    fn kinds(text: &str) -> Vec<BlockKind> {
        parse(&lines_of(text), false).blocks.into_iter().map(|block| block.kind).filter(|kind| !matches!(kind, BlockKind::Blank)).collect()
    }

    #[test]
    fn the_kinds_of_block_are_read() {
        let found = kinds(SAMPLE);
        assert!(matches!(found[0], BlockKind::Front));
        assert!(found.contains(&BlockKind::Text { heading: 1 }));
        assert!(found.iter().filter(|k| matches!(k, BlockKind::Text { heading: 2 })).count() >= 1, "setext level 2 is a heading");
        assert!(found.contains(&BlockKind::Code(Some("rust".to_string()))));
        assert!(found.contains(&BlockKind::Rule));
        assert!(found.contains(&BlockKind::Table));
        assert!(found.contains(&BlockKind::Raw), "html and the reference line stay as source");
        assert_eq!(kinds("![A picture](pic.png)\n"), vec![BlockKind::Text { heading: 0 }], "no folder, no picture");
        let with = parse(&lines_of("![A picture](pic.png)\n"), true);
        assert!(matches!(&with.blocks[0].kind, BlockKind::Picture { path, alt } if path == "pic.png" && alt == "A picture"));
    }

    fn laid(block: &RichBlock, touched: Option<(usize, usize)>) -> Laid {
        let ctx = eframe::egui::Context::default();
        let mut result = None;
        let _ = ctx.run_ui(eframe::egui::RawInput::default(), |_| result = Some(layout(&ctx, block, touched, 500.0, 0.0)));
        result.unwrap()
    }

    fn shown(block: &RichBlock, touched: Option<(usize, usize)>) -> String {
        let laid = laid(block, touched);
        laid.galley.job.text.clone()
    }

    #[test]
    fn markup_shows_only_where_the_caret_is() {
        let parsed = parse(&lines_of("## A **bold** word and `code`\n"), false);
        let block = &parsed.blocks[0];
        assert_eq!(shown(block, None), "A bold word and code");
        // Anywhere on a heading's line brings its marks out.
        assert_eq!(shown(block, Some((25, 25))), "## A bold word and `code`", "the heading's mark shows, and the code's ticks as the caret is against them");
        // Against the bold span: its stars show, the heading's too.
        let text = shown(block, Some((5, 5)));
        assert!(text.starts_with("## A **bold** word"), "{text}");
        // A selection shows the marks of every span it touches.
        let all = shown(block, Some((0, block.len())));
        assert_eq!(all, "## A **bold** word and `code`");
    }

    #[test]
    fn a_plain_paragraph_with_the_caret_in_it_looks_the_same() {
        let parsed = parse(&lines_of("Just some words\nover two lines\n"), false);
        let block = &parsed.blocks[0];
        assert_eq!(shown(block, None), "Just some words over two lines");
        assert_eq!(shown(block, Some((3, 3))), "Just some words over two lines");
    }

    #[test]
    fn lists_quotes_and_tasks_are_drawn_and_their_marks_come_back() {
        let parsed = parse(&lines_of("- [ ] write it\n- [x] test it"), false);
        assert_eq!(parsed.blocks.len(), 2);
        let (first, second) = (&parsed.blocks[0], &parsed.blocks[1]);
        assert_eq!(first.marker.as_ref().map(|m| m.0.as_str()), Some("\u{2022}"));
        assert_eq!(first.indent, 1);
        assert_eq!(shown(first, None), "\u{2610} write it");
        assert_eq!(shown(second, None), "\u{2611} test it");
        assert_eq!(shown(first, Some((8, 8))), "- [ ] write it");
        let ticked = first.runs.iter().find(|run| run.task.is_some()).unwrap();
        assert_eq!((ticked.start, ticked.end, ticked.task), (2, 5, Some(false)));

        let numbered = parse(&lines_of("3. third\n4. fourth"), false);
        assert_eq!(numbered.blocks[0].marker.as_ref().map(|m| m.0.as_str()), Some("3."));
        assert_eq!(numbered.blocks[1].marker.as_ref().map(|m| m.0.as_str()), Some("4."));

        let quote = parse(&lines_of("> one\n> two"), false);
        assert_eq!(quote.blocks[0].quote, 1);
        assert_eq!(shown(&quote.blocks[0], None), "one two");
        assert_eq!(shown(&quote.blocks[0], Some((0, 0))), "> one two", "only the caret's line shows its mark");
        assert_eq!(shown(&quote.blocks[0], Some((8, 8))), "one > two");
    }

    #[test]
    fn code_blocks_hide_their_fences_until_the_caret_is_inside() {
        let parsed = parse(&lines_of("```rust\nfn main() {}\nlet x = 1;\n```\n"), false);
        let block = &parsed.blocks[0];
        assert_eq!(shown(block, None), "fn main() {}\nlet x = 1;");
        assert_eq!(shown(block, Some((10, 10))), "```rust\nfn main() {}\nlet x = 1;\n```");
        let plain = parse(&lines_of("    indented\n    code\n"), false);
        assert_eq!(shown(&plain.blocks[0], None), "indented\ncode");
        assert_eq!(shown(&plain.blocks[0], Some((2, 2))), "    indented\n    code");
    }

    #[test]
    fn a_tab_is_drawn_as_spaces_and_stays_a_tab() {
        let parsed = parse(&lines_of("a\tb\n"), false);
        let block = &parsed.blocks[0];
        assert_eq!(block.len(), 3);
        assert_eq!(shown(block, None), "a    b");
        let laid = laid(block, None);
        assert_eq!(laid.display_at(2), 5);
        assert_eq!(laid.source_at(5), 2);
    }

    #[test]
    fn the_bars_state_at_the_caret_follows_the_formats() {
        let mut buffer = TextBuffer::default();
        buffer.set_content(vec!["# A **bold** *and italic* word".to_string()]);
        let parsed = parse(&buffer.all_lines(), false);
        let block = &parsed.blocks[0];
        buffer.move_caret_to_char(0, 7);
        let state = bar_state(&buffer, Some(block));
        assert!(state.bold && !state.italic && state.heading == 1, "{state:?}");
        buffer.move_caret_to_char(0, 17);
        let state = bar_state(&buffer, Some(block));
        assert!(state.italic && !state.bold);
        buffer.move_caret_to_char(0, 29);
        assert_eq!(bar_state(&buffer, Some(block)), BarState { heading: 1, ..BarState::default() });
    }

    fn buffer_of(text: &str) -> TextBuffer {
        let mut buffer = TextBuffer::default();
        buffer.set_content(text.split('\n').map(str::to_string).collect());
        buffer.markdown = true;
        buffer
    }

    fn text_of(buffer: &TextBuffer) -> String {
        buffer.all_lines().iter().map(|l| l.to_string()).collect::<Vec<_>>().join("\n")
    }

    fn block_at(buffer: &TextBuffer) -> RichBlock {
        let parsed = parse(&buffer.all_lines(), false);
        parsed.blocks[parsed.line_block[buffer.caret_line]].clone()
    }

    fn format(buffer: &mut TextBuffer, format: Format) {
        let block = block_at(buffer);
        toggle_format(buffer, &block, format);
    }

    fn link(buffer: &mut TextBuffer, picture: bool) {
        let block = block_at(buffer);
        make_link(buffer, &block, picture);
    }

    fn code_block(buffer: &mut TextBuffer) {
        let block = block_at(buffer);
        toggle_code_block(buffer, Some(&block));
    }

    #[test]
    fn bold_wraps_a_selection_and_takes_the_marks_off_again() {
        let mut buffer = buffer_of("make this bold please");
        buffer.select_chars((0, 5), (0, 9));
        format(&mut buffer, Format::Bold);
        assert_eq!(text_of(&buffer), "make **this** bold please");
        assert_eq!(buffer.selection_text(), "this", "the words stay selected");
        format(&mut buffer, Format::Bold);
        assert_eq!(text_of(&buffer), "make this bold please");
        assert_eq!(buffer.selection_text(), "this");
        // With the marks themselves inside the selection.
        buffer.select_chars((0, 5), (0, 9));
        format(&mut buffer, Format::Bold);
        buffer.select_chars((0, 5), (0, 13));
        format(&mut buffer, Format::Bold);
        assert_eq!(text_of(&buffer), "make this bold please");
        // One step to undo each.
        buffer.undo();
        assert_eq!(text_of(&buffer), "make **this** bold please");
    }

    #[test]
    fn with_nothing_selected_a_pair_of_marks_goes_in_or_the_marks_round_the_caret_come_off() {
        let mut buffer = buffer_of("a b");
        buffer.move_caret_to_char(0, 1);
        format(&mut buffer, Format::Italic);
        assert_eq!(text_of(&buffer), "a** b");
        buffer.type_text("x");
        assert_eq!(text_of(&buffer), "a*x* b");
        // Inside bold text, bold takes its own marks off, wherever the caret is in it.
        let mut buffer = buffer_of("one **two** three");
        buffer.move_caret_to_char(0, 7);
        format(&mut buffer, Format::Bold);
        assert_eq!(text_of(&buffer), "one two three");
        assert_eq!((buffer.caret_line, buffer.caret_char_position().1), (0, 5), "the caret stays in its word");
        let mut buffer = buffer_of("`x`");
        buffer.move_caret_to_char(0, 1);
        format(&mut buffer, Format::Code);
        assert_eq!(text_of(&buffer), "x");
    }

    #[test]
    fn a_link_wraps_the_selection_and_leaves_the_caret_in_the_address() {
        let mut buffer = buffer_of("see the docs now");
        buffer.select_chars((0, 8), (0, 12));
        link(&mut buffer, false);
        assert_eq!(text_of(&buffer), "see the [docs]() now");
        assert_eq!(buffer.caret_char_position(), (0, 15));
        buffer.type_text("https://example.org");
        assert_eq!(text_of(&buffer), "see the [docs](https://example.org) now");
        let mut buffer = buffer_of("x");
        link(&mut buffer, true);
        assert_eq!(text_of(&buffer), "![]()x");
    }

    #[test]
    fn headings_lists_and_quotes_toggle_on_the_lines_chosen() {
        let mut buffer = buffer_of("title\nbody");
        set_heading(&mut buffer, 2);
        assert_eq!(text_of(&buffer), "## title\nbody");
        assert_eq!(buffer.caret_char_position().0, 0);
        set_heading(&mut buffer, 1);
        assert_eq!(text_of(&buffer), "# title\nbody");
        set_heading(&mut buffer, 0);
        assert_eq!(text_of(&buffer), "title\nbody");

        let mut buffer = buffer_of("one\ntwo\n\nthree");
        buffer.select_chars((0, 0), (3, 5));
        toggle_list(&mut buffer, ListKind::Numbered);
        assert_eq!(text_of(&buffer), "1. one\n2. two\n\n3. three");
        toggle_list(&mut buffer, ListKind::Numbered);
        assert_eq!(text_of(&buffer), "one\ntwo\n\nthree");
        toggle_list(&mut buffer, ListKind::Bullet);
        assert_eq!(text_of(&buffer), "- one\n- two\n\n- three");
        toggle_list(&mut buffer, ListKind::Task);
        assert_eq!(text_of(&buffer), "- [ ] one\n- [ ] two\n\n- [ ] three", "a bullet becomes a task");
        toggle_quote(&mut buffer);
        assert_eq!(text_of(&buffer), "> - [ ] one\n> - [ ] two\n\n> - [ ] three");
        toggle_quote(&mut buffer);
        assert_eq!(text_of(&buffer), "- [ ] one\n- [ ] two\n\n- [ ] three");
    }

    #[test]
    fn a_code_block_goes_round_the_lines_and_comes_off_again() {
        let mut buffer = buffer_of("before\n\nlet x = 1;\nlet y = 2;\n\nafter");
        buffer.move_caret_to_char(2, 3);
        code_block(&mut buffer);
        assert_eq!(text_of(&buffer), "before\n\n```\nlet x = 1;\nlet y = 2;\n```\n\nafter");
        buffer.move_caret_to_char(3, 2);
        code_block(&mut buffer);
        assert_eq!(text_of(&buffer), "before\n\nlet x = 1;\nlet y = 2;\n\nafter");
    }

    #[test]
    fn a_table_and_a_rule_go_in_after_the_line() {
        let mut buffer = buffer_of("text\nmore");
        insert_table(&mut buffer);
        let text = text_of(&buffer);
        assert!(text.starts_with("text\n\n| Heading | Heading | Heading |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |\nmore"), "{text}");
        assert_eq!(buffer.caret_char_position(), (4, 2), "in the first empty cell");
        let mut buffer = buffer_of("text\n\nmore");
        buffer.move_caret_to_char(1, 0);
        insert_rule(&mut buffer);
        assert_eq!(text_of(&buffer), "text\n---\nmore");
    }

    #[test]
    fn enter_carries_lists_and_quotes_on_and_ends_them() {
        let mut buffer = buffer_of("- one");
        buffer.move_caret_to_char(0, 5);
        enter(&mut buffer, false);
        assert_eq!(text_of(&buffer), "- one\n- ");
        enter(&mut buffer, false);
        assert_eq!(text_of(&buffer), "- one\n");
        let mut buffer = buffer_of("1. one");
        buffer.move_caret_to_char(0, 6);
        enter(&mut buffer, false);
        assert_eq!(text_of(&buffer), "1. one\n2. ");
        let mut buffer = buffer_of("- [x] done");
        buffer.move_caret_to_char(0, 10);
        enter(&mut buffer, false);
        assert_eq!(text_of(&buffer), "- [x] done\n- [ ] ", "a new task is not yet done");
        let mut buffer = buffer_of("> said");
        buffer.move_caret_to_char(0, 6);
        enter(&mut buffer, false);
        assert_eq!(text_of(&buffer), "> said\n> ");
        enter(&mut buffer, false);
        assert_eq!(text_of(&buffer), "> said\n");
        // In code, Enter is Enter: a dash isn't a list.
        let mut buffer = buffer_of("```\n- x");
        buffer.move_caret_to_char(1, 3);
        enter(&mut buffer, true);
        assert_eq!(text_of(&buffer), "```\n- x\n");
        let mut buffer = buffer_of("- item");
        buffer.move_caret_to_char(0, 6);
        soft_enter(&mut buffer);
        assert_eq!(text_of(&buffer), "- item  \n  ");
    }

    #[test]
    fn tab_steps_a_list_item_in_and_out_and_backspace_takes_a_mark_off() {
        let mut buffer = buffer_of("- one\n- two");
        buffer.move_caret_to_char(1, 5);
        assert!(tab_in_list(&mut buffer, false));
        assert_eq!(text_of(&buffer), "- one\n  - two");
        assert_eq!(buffer.caret_char_position(), (1, 7));
        assert!(tab_in_list(&mut buffer, true));
        assert_eq!(text_of(&buffer), "- one\n- two");
        let mut plain = buffer_of("text");
        assert!(!tab_in_list(&mut plain, false));

        let mut buffer = buffer_of("- one");
        buffer.move_caret_to_char(0, 2);
        assert!(backspace_mark(&mut buffer));
        assert_eq!(text_of(&buffer), "one");
        let mut buffer = buffer_of("## Title");
        buffer.move_caret_to_char(0, 3);
        assert!(backspace_mark(&mut buffer));
        assert_eq!(text_of(&buffer), "Title");
        let mut buffer = buffer_of("## Title");
        buffer.move_caret_to_char(0, 5);
        assert!(!backspace_mark(&mut buffer), "only just after the mark");
    }

    #[test]
    fn prefixes_are_read_from_a_line() {
        let prefix = prefix_of("  > - [x] done");
        assert_eq!((prefix.quote.as_str(), prefix.indent.as_str(), prefix.list), ("  > ", "", Some(ListKind::Task)));
        assert_eq!(prefix_of("12. x").list, Some(ListKind::Numbered));
        assert_eq!(prefix_of("-x").list, None);
        assert_eq!(prefix_of("plain").length, 0);
        assert_eq!(heading_prefix("### x"), (3, 4));
        assert_eq!(heading_prefix("####### x"), (0, 0));
        assert_eq!(heading_prefix("#x"), (0, 0));
    }

    #[test]
    fn the_maps_between_the_page_and_the_source_cover_every_place_and_never_land_inside_marks() {
        let parsed = parse(&lines_of(SAMPLE), true);
        for (number, block) in parsed.blocks.iter().enumerate() {
            // With nothing touched, and with the caret at every place in turn (which brings the marks out).
            let mut cases: Vec<Option<(usize, usize)>> = vec![None];
            cases.extend((0..=block.len()).map(|at| Some((at, at))));
            cases.push(Some((0, block.len())));
            for touched in cases {
                let laid = laid(block, touched);
                for place in 0..=block.len() {
                    let display = laid.display_at(place);
                    assert!(display <= laid.display_len, "block {number}: place {place} is drawn at {display} of {}", laid.display_len);
                    let back = laid.source_at(display);
                    assert!(back <= block.len());
                    // Marks that are showing can be clicked between the characters of, and that goes to an edge.
                    let landed = if touched.is_none() { back } else { block.snap_out(back) };
                    assert!(!block.runs.iter().any(|run| run.atomic && run.start < landed && landed < run.end), "block {number} ({:?}), touched {touched:?}: place {place} lands inside a mark at {landed}", block.kind);
                }
                for display in 0..=laid.display_len {
                    let source = laid.source_at(display);
                    assert!(source <= block.len(), "block {number}: display {display} maps to {source}");
                    let landed = if touched.is_none() { source } else { block.snap_out(source) };
                    assert!(!block.runs.iter().any(|run| run.atomic && run.start < landed && landed < run.end), "block {number}: display {display} lands inside a mark at {landed}");
                    // The way there and back lands on the same drawn place, where nothing stands in for the text.
                    if block.runs.iter().all(|run| run.replace.is_none() && run.conceal.as_ref().is_none_or(|c| c.instead.is_empty())) {
                        assert_eq!(laid.display_at(source), display, "block {number}, touched {touched:?}: display {display} -> source {source}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_big_file_is_read_in_a_blink() {
        let mut text = String::new();
        for n in 0..4000 {
            text.push_str(&format!("# Section {n}\n\nSome *words* and **more** with `code` and a [link](x.md).\n\n- one\n- two\n\n```\ncode {n}\n```\n\n"));
        }
        let lines = lines_of(&text);
        assert!(lines.len() >= 40_000);
        let started = std::time::Instant::now();
        let parsed = parse(&lines, false);
        assert!(parsed.blocks.len() > 20_000);
        // Generous, for a slow machine running tests with others.
        assert!(started.elapsed() < std::time::Duration::from_secs(5), "{:?}", started.elapsed());
    }

    fn lines(text: &str) -> Vec<Arc<str>> {
        text.split('\n').map(Arc::from).collect()
    }

    #[test]
    fn mermaid_and_displayed_formulas_are_figures_and_the_rest_is_kept() {
        let text = sample_two();
        let all = lines(&text);
        let parsed = parse(&all, true);
        let figures: Vec<(&str, &str)> = parsed.blocks.iter().filter_map(|b| match &b.kind {
            BlockKind::Figure { what, source } => Some((what.as_str(), source.as_str())),
            _ => None,
        }).collect();
        assert_eq!(figures, vec![("mermaid", "graph TD\n  A[Start] --> B[End]\n"), ("math", "\\sum_{i=1}^{n} \\frac{1}{i}"), ("math", "\\int_0^1 x\\,dx")]);
        // Every line is still in exactly one block, and a block's runs are all of its text.
        let mut next = 0;
        for block in &parsed.blocks {
            assert_eq!(block.first_line, next);
            next = block.last_line + 1;
            let source: String = block.runs.iter().map(|r| r.text.as_str()).collect();
            let expected: Vec<&str> = (block.first_line..=block.last_line).map(|l| &*all[l]).collect();
            let expected = expected.join("\n");
            // The runs are the block's characters, however they are drawn.
            assert_eq!(source.chars().count(), expected.chars().count(), "{:?}", block.kind);
        }
        assert_eq!(next, all.len());
        // Pictures from the internet are blocks of their own.
        assert!(parsed.blocks.iter().any(|b| matches!(&b.kind, BlockKind::Picture { path, .. } if path == "https://example.org/a.png")));
        // A dollar sign that isn't a formula is only text.
        let price = parsed.blocks.iter().find(|b| b.runs.iter().any(|r| r.text.contains("Price"))).unwrap();
        assert!(price.runs.iter().all(|r| r.maths.is_none()));
    }

    #[test]
    fn a_formula_in_a_line_is_room_in_the_text_until_the_caret_comes() {
        let ctx = eframe::egui::Context::default();
        let _ = ctx.run_ui(Default::default(), |_| {});
        let parsed = parse(&lines("Inline $x^2$ here."), true);
        let block = &parsed.blocks[0];
        assert_eq!(block.runs.iter().filter(|r| r.maths.as_deref() == Some("x^2")).count(), 1);
        let away = layout(&ctx, block, None, 600.0, 0.0);
        assert_eq!(away.formulas.len(), 1);
        let spaces = away.display_len - "Inline  here.".chars().count();
        assert!(spaces >= 2, "room is left for the formula: {spaces}");
        let near = layout(&ctx, block, Some((8, 8)), 600.0, 0.0);
        assert!(near.formulas.is_empty(), "the source shows with the caret in it");
        assert_eq!(near.display_len, "Inline $x^2$ here.".chars().count());
        // Spelling is checked in the words, and not in the room for the formula nor in code.
        let words = parse(&lines("Hello `code` and $x$ **bold** word"), true);
        let laid = layout(&ctx, &words.blocks[0], None, 600.0, 0.0);
        let prose = laid.prose(&words.blocks[0]);
        assert!(prose.starts_with("Hello "), "{prose:?}");
        assert!(!prose.contains("code"), "{prose:?}");
        assert!(prose.contains("bold") && prose.contains("word"));
        assert_eq!(prose.chars().count(), laid.display_len);
    }

    #[test]
    fn a_figure_shows_its_source_only_with_the_caret_in_it() {
        let ctx = eframe::egui::Context::default();
        let _ = ctx.run_ui(Default::default(), |_| {});
        let parsed = parse(&lines("```mermaid\ngraph TD\n  A-->B\n```"), true);
        let block = &parsed.blocks[0];
        assert!(matches!(block.kind, BlockKind::Figure { .. }));
        let away = layout(&ctx, block, None, 600.0, 80.0);
        assert!(!away.shows_source);
        assert_eq!(away.display_len, 0, "no source at all");
        assert_eq!(away.object_height, 80.0);
        let inside = layout(&ctx, block, Some((12, 12)), 600.0, 80.0);
        assert!(inside.shows_source);
        assert_eq!(inside.object_height, 80.0, "the drawing stays under the source");
        assert!(inside.height > away.height + 30.0);
        assert!(inside.boxed.is_some());
    }

    #[test]
    fn link_addresses_and_links_made_to_an_address() {
        assert!(is_address("https://example.org/a?b=c"));
        assert!(is_address(" mailto:me@example.org "));
        assert!(!is_address("example.org"));
        assert!(!is_address("https://"));
        assert!(!is_address("see https://example.org"));
        let mut buffer = TextBuffer::default();
        buffer.set_content(vec!["go to the site now".to_string()]);
        let block = parse(&lines("go to the site now"), true).blocks.remove(0);
        buffer.select_chars((0, 10), (0, 14));
        make_link_to(&mut buffer, &block, false, "https://x.org");
        assert_eq!(buffer.line(0).to_string(), "go to the [site](https://x.org) now");
        assert_eq!(buffer.caret_char_position(), (0, 31), "after the link");
        buffer.undo();
        buffer.move_caret_to_char(0, 3);
        make_link_to(&mut buffer, &block, false, "https://x.org");
        assert_eq!(buffer.line(0).to_string(), "go [](https://x.org)to the site now");
        assert_eq!(buffer.caret_char_position(), (0, 4), "in the brackets, for the words");
        buffer.undo();
        buffer.set_content(vec!["see https://x.org now".to_string()]);
        let block = parse(&lines("see https://x.org now"), true).blocks.remove(0);
        buffer.select_chars((0, 4), (0, 17));
        make_autolink(&mut buffer, &block);
        assert_eq!(buffer.line(0).to_string(), "see <https://x.org> now");
    }

    /// Where a block starts and ends, what it is and what it reads as, to compare two readings.
    fn shape(parsed: &Parsed) -> Vec<(usize, usize, u64)> {
        parsed.blocks.iter().map(|b| (b.first_line, b.last_line, b.id)).collect()
    }

    fn long_text(sections: usize) -> String {
        let mut text = String::new();
        for n in 0..sections {
            text.push_str(&format!("## Heading {n}\n\nParagraph *with* **marks** {n}.\n\n- a\n- b\n\n> quote {n}\n\n| x | y |\n|---|---|\n| {n} | 2 |\n\n"));
        }
        text
    }

    #[test]
    fn reading_again_only_round_an_edit_gives_what_reading_it_all_would() {
        let base = lines(&long_text(500));
        assert!(base.len() > WHOLE_FILE_BELOW);
        let edits: Vec<(&str, usize, usize, Vec<&str>)> = vec![
            ("a word in a paragraph", 1002, 1003, vec!["Paragraph *with* **marks** changed."]),
            ("a line added to a paragraph", 1002, 1003, vec!["Paragraph *with*", "**marks** two lines now."]),
            ("a blank line taken out, joining blocks", 1003, 1004, vec![]),
            ("a new paragraph put in", 1004, 1004, vec!["", "A whole new paragraph.", ""]),
            ("an item in a list", 1005, 1006, vec!["- a changed", "- and another"]),
            ("a heading made a paragraph", 1000, 1001, vec!["Heading no more"]),
            ("a cell in a table", 1011, 1012, vec!["| 5 | 6 | 7 |"]),
            ("the first line", 0, 1, vec!["## Heading zero, changed"]),
            ("the last line", base.len() - 2, base.len() - 1, vec!["the end"]),
            ("a quote line", 1008, 1009, vec!["> quote changed", "> and more"]),
        ];
        for (what, from, to, replacement) in edits {
            let mut changed: Vec<Arc<str>> = base[..from].to_vec();
            changed.extend(replacement.iter().map(|l| Arc::<str>::from(*l)));
            changed.extend_from_slice(&base[to..]);
            let again = reparse(parse(&base, true), &base, &changed, true).unwrap_or_else(|| panic!("{what}: a long file is read in part"));
            let whole = parse(&changed, true);
            assert_eq!(shape(&again), shape(&whole), "{what}");
            assert_eq!(again.line_block, whole.line_block, "{what}");
        }
        // Edits that could change the reading of lines far away are read whole.
        for (what, line) in [("a fence", "```rust"), ("a formula block", "$$"), ("a comment", "<!-- hidden"), ("a link definition", "[x]: https://example.org")] {
            let mut changed = base.clone();
            changed.insert(1002, Arc::from(line));
            assert!(reparse(parse(&base, true), &base, &changed, true).is_none(), "{what}");
        }
        // An edit that changes nothing, and a short file.
        assert!(reparse(parse(&base, true), &base, &base, true).is_some());
        let short = lines("a\n\nb");
        assert!(reparse(parse(&short, true), &short, &lines("a\n\nc"), true).is_none());
    }

    #[test]
    fn reading_again_follows_a_run_of_edits_in_a_long_file() {
        let mut current = lines(&long_text(400));
        let mut parsed = parse(&current, true);
        for step in 0..30usize {
            let at = 200 + step * 37;
            let mut next = current.clone();
            match step % 3 {
                0 => next[at] = Arc::from(format!("{} {step}", next[at])),
                1 => next.insert(at, Arc::from("")),
                _ => {
                    next.remove(at);
                }
            }
            parsed = match reparse(parsed, &current, &next, true) {
                Some(again) => again,
                None => parse(&next, true),
            };
            assert_eq!(shape(&parsed), shape(&parse(&next, true)), "after step {step}");
            current = next;
        }
    }
}
