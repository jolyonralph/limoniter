//! Tree-sitter in the editor: colouring from each language's `highlights.scm`, folding by the syntax tree,
//! Expand and Shrink Selection by node, and the functions and classes for the outline and breadcrumbs from
//! `tags.scm`. The parser itself is in `treesitter`.
//!
//! A document's tree is brought up to date after each change by an incremental reparse. When the last parse
//! was quick it's done there and then; otherwise it goes to another thread and the lines it hasn't caught up with
//! keep their grammar colours until it's back, so typing never waits. Colouring by grammars (syntect) still runs
//! underneath: brackets, strings and comments for spell checking come from it, and its colours are what's
//! shown with Tree-sitter colouring switched off (Settings, Appearance) or in a language Tree-sitter doesn't have here.
//! None of this is used for files of 64 MB or more, which are kept on disk.

use crate::text_buffer::TextBuffer;
use crate::treesitter::{self, InputEdit, Language, Parser, Query, Tree};
use eframe::egui::Color32;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use syntect::highlighting::{Highlighter, Theme};
use syntect::parsing::{Scope, ScopeStack};

/// A parse that took longer than this goes to another thread next time.
const QUICK_PARSE: Duration = Duration::from_millis(6);
/// A file bigger than this (in bytes) has its first parse on another thread.
const FIRST_PARSE_HERE: usize = 64 * 1024;
/// Lines coloured together, from one run of the highlight query.
const CHUNK_LINES: usize = 64;
/// Longer lines are left to the grammar, as in `highlight`.
const MAX_LINE_BYTES: usize = 16 * 1024;
/// Folds longer than this aren't offered, as with folding by indent.
const MOST_FOLD_LINES: usize = 50_000;

static ENABLED: AtomicBool = AtomicBool::new(true);

/// Switches Tree-sitter colouring, folding and selection on or off (Settings, Appearance).
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// The Tree-sitter language for one of the grammar (syntect) names.
pub fn language_for(syntax_name: &str) -> Option<&'static str> {
    Some(match syntax_name {
        "JSON" => "json",
        "Rust" => "rust",
        "C" => "c",
        "C++" => "cpp",
        "Python" => "python",
        "JavaScript" | "JavaScript (Babel)" => "javascript",
        "TypeScript" => "typescript",
        "TypeScriptReact" => "tsx",
        "Go" => "go",
        "Java" => "java",
        "Bourne Again Shell (bash)" => "bash",
        "PHP" => "php",
        _ => return None,
    })
}

/// A language's query of one kind (`highlights` or `tags`), compiled once.
fn query(language: &'static str, kind: &'static str) -> Option<Arc<Query>> {
    type Cache = Mutex<HashMap<(&'static str, &'static str), Option<Arc<Query>>>>;
    static QUERIES: OnceLock<Cache> = OnceLock::new();
    let mut cache = QUERIES.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    cache
        .entry((language, kind))
        .or_insert_with(|| {
            let source = query_source(language, kind)?;
            let grammar = treesitter::languages::get(language)?;
            Query::new(grammar, source).ok().map(Arc::new)
        })
        .clone()
}

fn query_source(language: &str, kind: &str) -> Option<&'static str> {
    macro_rules! queries {
        ($($name:literal),*) => {
            match (language, kind) {
                $(
                    ($name, "highlights") => Some(include_str!(concat!("../data/treesitter/queries/", $name, "-highlights.scm"))),
                )*
                ("rust", "tags") => Some(include_str!("../data/treesitter/queries/rust-tags.scm")),
                ("c", "tags") => Some(include_str!("../data/treesitter/queries/c-tags.scm")),
                ("cpp", "tags") => Some(include_str!("../data/treesitter/queries/cpp-tags.scm")),
                ("python", "tags") => Some(include_str!("../data/treesitter/queries/python-tags.scm")),
                ("javascript", "tags") => Some(include_str!("../data/treesitter/queries/javascript-tags.scm")),
                ("typescript", "tags") => Some(include_str!("../data/treesitter/queries/typescript-tags.scm")),
                ("tsx", "tags") => Some(include_str!("../data/treesitter/queries/tsx-tags.scm")),
                ("go", "tags") => Some(include_str!("../data/treesitter/queries/go-tags.scm")),
                ("java", "tags") => Some(include_str!("../data/treesitter/queries/java-tags.scm")),
                ("php", "tags") => Some(include_str!("../data/treesitter/queries/php-tags.scm")),
                _ => None,
            }
        };
    }
    queries!("json", "rust", "c", "cpp", "python", "javascript", "typescript", "tsx", "go", "java", "bash", "php")
}

/// The theme scope a highlight capture is coloured as, the way Sublime Text's grammars name theirs. A name not
/// listed falls back to its first part (`function.method.call` to `function.method`, then `function`).
pub fn scope_for(capture: &str) -> Option<&'static str> {
    let mut name = capture;
    loop {
        let scope = match name {
            "attribute" => Some("entity.other.attribute-name"),
            "comment" | "comment.documentation" => Some("comment"),
            "constant" => Some("constant.other"),
            "constant.builtin" | "boolean" => Some("constant.language"),
            "number" | "float" => Some("constant.numeric"),
            "constructor" => Some("entity.name.function.constructor"),
            "embedded" => Some("punctuation.section.embedded"),
            "escape" | "string.escape" => Some("constant.character.escape"),
            "function" | "function.method" | "function.call" => Some("entity.name.function"),
            "function.builtin" => Some("support.function"),
            "function.macro" => Some("support.function.macro"),
            "function.special" => Some("entity.name.function.preprocessor"),
            "keyword" => Some("keyword.control"),
            "keyword.operator" | "operator" => Some("keyword.operator"),
            "label" => Some("entity.name.label"),
            "module" | "namespace" => Some("entity.name.namespace"),
            "module.builtin" => Some("support.module"),
            "property" => Some("variable.other.member"),
            "punctuation" => Some("punctuation"),
            "punctuation.bracket" => Some("punctuation.section"),
            "punctuation.delimiter" | "delimiter" => Some("punctuation.separator"),
            "punctuation.special" => Some("punctuation.definition"),
            "string" => Some("string.quoted"),
            "string.special" | "string.regex" | "string.regexp" => Some("string.regexp"),
            "string.special.key" => Some("support.type.property-name"),
            "tag" => Some("entity.name.tag"),
            "type" => Some("entity.name.type"),
            "type.builtin" => Some("storage.type"),
            "variable" => Some("variable.other"),
            "variable.builtin" => Some("variable.language"),
            "variable.parameter" => Some("variable.parameter"),
            _ => None,
        };
        if scope.is_some() {
            return scope;
        }
        name = &name[..name.rfind('.')?];
    }
}

/// The colour a theme gives each capture of a query (None: plain text).
fn capture_colours(query: &Query, theme: &Theme) -> Vec<Option<Color32>> {
    let highlighter = Highlighter::new(theme);
    query
        .capture_names()
        .iter()
        .map(|name| {
            let scope = Scope::new(scope_for(name)?).ok()?;
            let mut stack = ScopeStack::new();
            stack.push(Scope::new("source").ok()?);
            stack.push(scope);
            let style = highlighter.style_for_stack(stack.as_slice());
            let colour = style.foreground;
            Some(Color32::from_rgb(colour.r, colour.g, colour.b))
        })
        .collect()
}

/// The text a tree was made from: the lines joined by line feeds, with where each starts.
#[derive(Clone, Default)]
struct Text {
    bytes: Arc<Vec<u8>>,
    line_starts: Arc<Vec<usize>>,
}

impl Text {
    fn of(buffer: &TextBuffer) -> Text {
        let lines = buffer.all_lines();
        let mut bytes = Vec::with_capacity(lines.iter().map(|l| l.len() + 1).sum());
        let mut line_starts = Vec::with_capacity(lines.len());
        for (n, line) in lines.iter().enumerate() {
            if n > 0 {
                bytes.push(b'\n');
            }
            line_starts.push(bytes.len());
            bytes.extend_from_slice(line.as_bytes());
        }
        Text { bytes: Arc::new(bytes), line_starts: Arc::new(line_starts) }
    }

    fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    /// The bytes of a line, without its line feed.
    fn line_range(&self, line: usize) -> Option<std::ops::Range<usize>> {
        let start = *self.line_starts.get(line)?;
        let end = self.line_starts.get(line + 1).map_or(self.bytes.len(), |next| next - 1);
        Some(start..end)
    }

    fn line(&self, line: usize) -> &[u8] {
        self.line_range(line).map_or(&[][..], |r| &self.bytes[r])
    }

    /// The line a byte is on, and the character along it.
    fn place_of(&self, byte: usize) -> (usize, usize) {
        let line = self.line_starts.partition_point(|&start| start <= byte).saturating_sub(1);
        let start = self.line_starts.get(line).copied().unwrap_or(0);
        let upto = &self.bytes[start..byte.min(self.bytes.len()).max(start)];
        (line, String::from_utf8_lossy(upto).chars().count())
    }

    /// The byte at a line and character.
    fn byte_of(&self, line: usize, index: usize) -> usize {
        let Some(range) = self.line_range(line) else { return self.bytes.len() };
        let text = String::from_utf8_lossy(&self.bytes[range.clone()]).into_owned();
        range.start + text.char_indices().nth(index).map_or(text.len(), |(at, _)| at)
    }
}

/// The change from one text to another, as one edit (whatever is the same at the start and end is kept).
fn edit_between(old: &[u8], new: &[u8]) -> Option<InputEdit> {
    if old == new {
        return None;
    }
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let most_suffix = old.len().min(new.len()) - prefix;
    let suffix = old.iter().rev().zip(new.iter().rev()).take(most_suffix).take_while(|(a, b)| a == b).count();
    Some(InputEdit::from_texts(old, new, prefix, old.len() - suffix, new.len() - suffix))
}

struct Parsed {
    version: u64,
    text: Text,
    tree: Option<Tree>,
    took: Duration,
}

fn parse(language: &'static Language, text: &Text, old_tree: Option<Tree>) -> (Option<Tree>, Duration) {
    let began = Instant::now();
    let mut parser = Parser::new();
    parser.set_language(language);
    let tree = parser.parse(&text.bytes, old_tree.as_ref());
    (tree, began.elapsed())
}

/// One document's syntax tree, kept up to date with its text.
#[derive(Default)]
pub struct DocTree {
    language: Option<&'static str>,
    text: Text,
    tree: Option<Tree>,
    /// The buffer version the tree is for, and the one being parsed on another thread.
    version: u64,
    pending: Option<(u64, Receiver<Parsed>)>,
    /// While a parse is away, lines from here on have changed since the tree was made.
    stale_from: Option<usize>,
    last_took: Duration,
    /// Each line's colours as runs, worked out a chunk at a time; cleared with each new tree or colour scheme.
    spans: HashMap<usize, Vec<(usize, Color32)>>,
    colours: Option<(String, Vec<Option<Color32>>)>,
    folds: Option<Arc<BTreeMap<usize, usize>>>,
    /// Selections that Expand Selection grew from, for Shrink Selection.
    expansions: Vec<((usize, usize), (usize, usize))>,
}

/// What `update` did.
#[derive(Debug, PartialEq, Eq)]
pub enum Update {
    /// Nothing new.
    Same,
    /// A new tree: the lines' colours should be worked out again.
    NewTree,
}

impl DocTree {
    /// Whether a tree is in use for this document.
    pub fn is_active(&self) -> bool {
        self.tree.is_some()
    }

    /// Whether a parse is away on another thread.
    pub fn is_parsing(&self) -> bool {
        self.pending.is_some()
    }

    fn clear(&mut self) {
        *self = DocTree::default();
    }

    /// Brings the tree up to date with the buffer, if the language has one and it's switched on.
    pub fn update(&mut self, syntax_name: &str, buffer: &TextBuffer) -> Update {
        self.update_as(enabled(), syntax_name, buffer)
    }

    fn update_as(&mut self, on: bool, syntax_name: &str, buffer: &TextBuffer) -> Update {
        let wanted = language_for(syntax_name).filter(|_| on && !buffer.is_disk_backed());
        if wanted != self.language {
            self.clear();
            self.language = wanted;
        }
        let Some(name) = self.language else { return Update::Same };
        let Some(language) = treesitter::languages::get(name) else {
            self.language = None;
            return Update::Same;
        };
        let mut update = Update::Same;
        if let Some((_, receiver)) = &self.pending {
            match receiver.try_recv() {
                Ok(parsed) => {
                    self.pending = None;
                    self.install(parsed);
                    update = Update::NewTree;
                }
                Err(TryRecvError::Empty) => return Update::Same,
                Err(TryRecvError::Disconnected) => self.pending = None,
            }
        }
        let version = buffer.version();
        if self.tree.is_some() && version == self.version {
            return update;
        }
        let text = Text::of(buffer);
        let mut old_tree = self.tree.clone();
        if let Some(tree) = &mut old_tree {
            match edit_between(&self.text.bytes, &text.bytes) {
                Some(edit) => tree.edit(&edit),
                None => {
                    // Only the version moved (an undo point, say): the tree still fits.
                    self.version = version;
                    return update;
                }
            }
        }
        // A small file's first parse, and any reparse when the last was quick, is done here; the rest go to a thread.
        let quick = match self.tree {
            None => text.bytes.len() < FIRST_PARSE_HERE,
            Some(_) => self.last_took < QUICK_PARSE,
        };
        if quick {
            let (tree, took) = parse(language, &text, old_tree);
            self.install(Parsed { version, text, tree, took });
            return Update::NewTree;
        }
        // Slow to parse: another thread does it, and the lines that changed keep their grammar colours meanwhile.
        let first_changed = self
            .text
            .line_starts
            .iter()
            .zip(text.line_starts.iter())
            .position(|(a, b)| a != b)
            .unwrap_or(self.text.line_count().min(text.line_count()))
            .saturating_sub(1);
        let first_changed = if self.tree.is_some() { first_changed } else { 0 };
        self.stale_from = Some(self.stale_from.map_or(first_changed, |s| s.min(first_changed)));
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (tree, took) = parse(language, &text, old_tree);
            let _ = send.send(Parsed { version, text, tree, took });
        });
        self.pending = Some((version, receive));
        update
    }

    fn install(&mut self, parsed: Parsed) {
        self.version = parsed.version;
        self.text = parsed.text;
        self.tree = parsed.tree;
        self.last_took = parsed.took;
        self.stale_from = None;
        self.spans.clear();
        self.folds = None;
    }

    /// A line's colours as runs of characters, when the tree has them (the line hasn't changed since it was made).
    pub fn line_spans(&mut self, line: usize, line_text: &str, theme_name: &str, theme: &Theme) -> Option<Vec<(usize, Color32)>> {
        let language = self.language?;
        self.tree.as_ref()?;
        if self.stale_from.is_some_and(|from| line >= from) || line_text.len() > MAX_LINE_BYTES {
            return None;
        }
        if self.text.line(line) != line_text.as_bytes() {
            return None;
        }
        if self.colours.as_ref().is_none_or(|(name, _)| name != theme_name) {
            let colours = capture_colours(&*query(language, "highlights")?, theme);
            self.colours = Some((theme_name.to_string(), colours));
            self.spans.clear();
        }
        if !self.spans.contains_key(&line) {
            self.colour_chunk(language, line - line % CHUNK_LINES, theme)?;
        }
        self.spans.get(&line).cloned()
    }

    fn colour_chunk(&mut self, language: &'static str, first: usize, theme: &Theme) -> Option<()> {
        let query = query(language, "highlights")?;
        let tree = self.tree.as_ref()?;
        let colours = &self.colours.as_ref()?.1;
        let plain = Highlighter::new(theme).get_default().foreground;
        let plain = Color32::from_rgb(plain.r, plain.g, plain.b);
        let last = (first + CHUNK_LINES).min(self.text.line_count());
        let start = self.text.line_starts.get(first).copied()?;
        let end = self.text.line_range(last.saturating_sub(1)).map_or(self.text.bytes.len(), |r| r.end);
        // Each byte's colour, from the captures in order. When several patterns capture one node, the last in the
        // query counts, as in Tree-sitter's own highlighter; an inner node's colour goes over its outer one's.
        let captures: Vec<_> = query
            .captures(tree.root_node(), &self.text.bytes, start..end)
            .into_iter()
            .filter(|(capture, _)| !query.capture_names()[capture.index as usize].starts_with('_'))
            .filter_map(|(capture, _)| Some((capture.node, colours.get(capture.index as usize).copied().flatten()?)))
            .collect();
        let mut final_colours: HashMap<usize, Color32> = HashMap::new();
        for (node, colour) in &captures {
            final_colours.insert(node.id(), *colour);
        }
        let mut painted: Vec<Option<Color32>> = vec![None; end - start];
        for (node, _) in &captures {
            let Some(colour) = final_colours.remove(&node.id()) else { continue };
            let from = node.start_byte().clamp(start, end) - start;
            let to = node.end_byte().clamp(start, end) - start;
            painted[from..to].fill(Some(colour));
        }
        for line in first..last {
            let Some(range) = self.text.line_range(line) else { break };
            let text = String::from_utf8_lossy(&self.text.bytes[range.clone()]).into_owned();
            let mut runs: Vec<(usize, Color32)> = Vec::new();
            for (at, _) in text.char_indices() {
                let colour = painted.get(range.start - start + at).copied().flatten().unwrap_or(plain);
                match runs.last_mut() {
                    Some((run, last)) if *last == colour => *run += 1,
                    _ => runs.push((1, colour)),
                }
            }
            self.spans.insert(line, runs);
        }
        Some(())
    }

    /// The folds the tree gives: for each line a node starts on and spans past, the last line folding it hides.
    /// A node whose last line only closes it stops the line before, so folding takes in that closing line the
    /// way it does with folding by indent.
    pub fn folds(&mut self) -> Option<Arc<BTreeMap<usize, usize>>> {
        if self.stale_from.is_some() {
            return None;
        }
        if let Some(folds) = &self.folds {
            return Some(folds.clone());
        }
        let tree = self.tree.as_ref()?;
        let mut folds = BTreeMap::new();
        let mut stack = vec![tree.root_node()];
        while let Some(node) = stack.pop() {
            let first = node.start_position().row as usize;
            let mut last = node.end_position().row as usize;
            if node.end_position().column == 0 && last > first {
                last -= 1;
            }
            if last > first && node.is_named() && node.parent().is_some() {
                let closing = String::from_utf8_lossy(self.text.line(last)).trim_start().chars().next();
                let only_closes = last > first + 1
                    && closing.is_some_and(|c| matches!(c, '}' | ')' | ']'))
                    && node.end_position().row as usize == last;
                let hide_to = if only_closes { last - 1 } else { last };
                if hide_to > first && hide_to - first <= MOST_FOLD_LINES {
                    let entry = folds.entry(first).or_insert(hide_to);
                    *entry = (*entry).max(hide_to);
                }
            }
            if last > first {
                for child in node.children() {
                    stack.push(child);
                }
            }
        }
        let folds = Arc::new(folds);
        self.folds = Some(folds.clone());
        Some(folds)
    }

    /// Grows the selection to the smallest node around it that's bigger. False when there's no tree or nothing
    /// bigger.
    pub fn expand_selection(&mut self, buffer: &mut TextBuffer) -> bool {
        if !self.tree_fits(buffer) {
            return false;
        }
        let Some(tree) = &self.tree else { return false };
        let (anchor, caret) = (buffer.anchor_char_position(), buffer.caret_char_position());
        let (from, to) = if anchor <= caret { (anchor, caret) } else { (caret, anchor) };
        let start = self.text.byte_of(from.0, from.1);
        let end = self.text.byte_of(to.0, to.1);
        let mut node = tree.root_node().descendant_for_byte_range(start, end);
        while let Some(n) = node {
            if (n.start_byte() < start || n.end_byte() > end) && n.start_byte() <= start && n.end_byte() >= end {
                break;
            }
            node = n.parent();
        }
        let Some(node) = node else { return false };
        // Trailing space and line feeds some grammars put in a node aren't selected.
        let mut node_end = node.end_byte();
        while node_end > node.start_byte() && self.text.bytes.get(node_end - 1).is_some_and(|b| b.is_ascii_whitespace()) {
            node_end -= 1;
        }
        let new_from = self.text.place_of(node.start_byte());
        let new_to = self.text.place_of(node_end.max(end));
        if (new_from, new_to) == (from, to) {
            return false;
        }
        self.expansions.push((anchor, caret));
        buffer.select_chars(new_from, new_to);
        true
    }

    /// Goes back to the selection before the last Expand Selection.
    pub fn shrink_selection(&mut self, buffer: &mut TextBuffer) -> bool {
        if !self.tree_fits(buffer) {
            self.expansions.clear();
            return false;
        }
        let Some((anchor, caret)) = self.expansions.pop() else { return false };
        buffer.select_chars(anchor, caret);
        true
    }

    /// Whether the tree is for the buffer as it is now.
    fn tree_fits(&self, buffer: &TextBuffer) -> bool {
        self.tree.is_some() && self.pending.is_none() && self.version == buffer.version()
    }
}

/// Parses some lines once, for the outline and the like.
fn parse_lines(language: &'static str, lines: &[Arc<str>]) -> Option<(Text, Tree)> {
    let grammar = treesitter::languages::get(language)?;
    let mut bytes = Vec::new();
    let mut line_starts = Vec::with_capacity(lines.len());
    for (n, line) in lines.iter().enumerate() {
        if n > 0 {
            bytes.push(b'\n');
        }
        line_starts.push(bytes.len());
        bytes.extend_from_slice(line.as_bytes());
    }
    if bytes.len() >= 64 * 1024 * 1024 {
        return None;
    }
    let text = Text { bytes: Arc::new(bytes), line_starts: Arc::new(line_starts) };
    let (tree, _) = parse(grammar, &text, None);
    Some((text, tree?))
}

/// The definitions `tags.scm` finds: line, name and whether it's a class (or the like) rather than a function.
pub fn definitions(syntax_name: &str, lines: &[Arc<str>]) -> Option<Vec<(usize, String, bool)>> {
    let language = language_for(syntax_name).filter(|_| enabled())?;
    let query = query(language, "tags")?;
    let (text, tree) = parse_lines(language, lines)?;
    let names = query.capture_names();
    let mut found = Vec::new();
    let mut impls: Vec<String> = Vec::new();
    for m in query.matches(tree.root_node(), &text.bytes, 0..text.bytes.len()) {
        let mut name = None;
        let mut kind = None;
        for capture in &m.captures {
            let capture_name = names[capture.index as usize].as_str();
            if capture_name == "name" {
                name = Some(capture.node);
            } else if let Some(rest) = capture_name.strip_prefix("definition.") {
                kind = Some(rest.to_string());
            } else if capture_name == "reference.implementation" {
                // A Rust impl block, where a type's methods are: it stands for the type in the outline.
                kind = Some("impl".to_string());
            }
        }
        let (Some(name), Some(kind)) = (name, kind) else { continue };
        let is_class = matches!(kind.as_str(), "class" | "interface" | "module" | "type" | "struct" | "enum" | "trait" | "impl");
        if kind == "impl" {
            // Only the type an impl is for, not the trait it implements.
            let is_type = name.parent().and_then(|p| p.child_by_field_name("type")).is_some_and(|t| t.id() == name.id());
            if !is_type {
                continue;
            }
            impls.push(name.utf8_text(&text.bytes).to_string());
        }
        let is_function = matches!(kind.as_str(), "function" | "method" | "macro");
        if !is_class && !is_function {
            continue;
        }
        let line = name.start_position().row as usize;
        let text = name.utf8_text(&text.bytes).to_string();
        found.push((line, text, is_class));
    }
    found.sort_by_key(|(line, _, _)| *line);
    found.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
    // A type with impl blocks is listed at each block, with its methods under it, rather than where it's declared.
    found.retain(|(line, name, is_class)| {
        !is_class || !impls.contains(name) || lines.get(*line).is_some_and(|l| l.trim_start().starts_with("impl"))
    });
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer_of(text: &str) -> TextBuffer {
        let mut buffer = TextBuffer::default();
        buffer.set_content(text.lines().map(str::to_string).collect());
        buffer
    }

    #[test]
    fn captures_map_to_theme_scopes_by_their_first_parts() {
        assert_eq!(scope_for("keyword"), Some("keyword.control"));
        assert_eq!(scope_for("function.method.call"), Some("entity.name.function"));
        assert_eq!(scope_for("string.special.symbol"), Some("string.regexp"));
        assert_eq!(scope_for("nothing.known"), None);
    }

    #[test]
    fn every_language_has_a_highlight_query_that_compiles() {
        for name in ["json", "rust", "c", "cpp", "python", "javascript", "typescript", "tsx", "go", "java", "bash", "php"] {
            let source = query_source(name, "highlights").expect("a query");
            let grammar = treesitter::languages::get(name).expect("a grammar");
            let compiled = Query::new(grammar, source);
            assert!(compiled.is_ok(), "{name}: {:?}", compiled.err());
            assert!(compiled.unwrap().pattern_count() > 0, "{name}");
        }
    }

    #[test]
    fn the_change_between_two_texts_is_one_edit() {
        let edit = edit_between(b"fn main() {}", b"fn mains() {}").expect("an edit");
        assert_eq!((edit.start_byte, edit.old_end_byte, edit.new_end_byte), (7, 7, 8));
        assert!(edit_between(b"same", b"same").is_none());
    }

    #[test]
    fn rust_folds_by_its_blocks() {
        let buffer = buffer_of("fn main() {\n    let x = 1;\n    let y = 2;\n}\n");
        let mut doc = DocTree::default();
        assert_eq!(doc.update("Rust", &buffer), Update::NewTree);
        let folds = doc.folds().expect("folds");
        // The closing brace is left for folding to take in, as with folding by indent.
        assert_eq!(folds.get(&0), Some(&2));
    }

    #[test]
    fn expand_and_shrink_selection_go_by_nodes() {
        let mut buffer = buffer_of("fn main() { let total = add(1, 2); }");
        let mut doc = DocTree::default();
        doc.update("Rust", &buffer);
        buffer.select_chars((0, 31), (0, 31));
        assert!(doc.expand_selection(&mut buffer));
        assert_eq!(buffer.selection_or_all().as_deref(), Some("2"));
        assert!(doc.expand_selection(&mut buffer));
        assert_eq!(buffer.selection_or_all().as_deref(), Some("(1, 2)"));
        assert!(doc.expand_selection(&mut buffer));
        assert_eq!(buffer.selection_or_all().as_deref(), Some("add(1, 2)"));
        assert!(doc.shrink_selection(&mut buffer));
        assert_eq!(buffer.selection_or_all().as_deref(), Some("(1, 2)"));
    }

    #[test]
    fn tags_give_functions_and_classes() {
        let lines: Vec<Arc<str>> =
            ["class Shape:", "    def area(self):", "        return 0", "", "def main():", "    pass"].into_iter().map(Arc::from).collect();
        let found = definitions("Python", &lines).expect("definitions");
        assert_eq!(found, vec![(0, "Shape".into(), true), (1, "area".into(), false), (4, "main".into(), false)]);
    }

    #[test]
    fn switched_off_it_does_nothing() {
        let buffer = buffer_of("fn main() {}");
        let mut doc = DocTree::default();
        assert_eq!(doc.update_as(false, "Rust", &buffer), Update::Same);
        assert!(!doc.is_active());
    }

    #[test]
    fn a_rust_raw_string_is_one_colour_and_the_last_pattern_wins() {
        let engine = crate::highlight::load_now();
        let theme = engine.scheme(&crate::theme::syntax_scheme());
        let lines = ["fn main() {", "    let raw = r#\"quoted \"text\"\"#;", "    counter.add(1);", "}"];
        let buffer = buffer_of(&lines.join("\n"));
        let mut doc = DocTree::default();
        doc.update("Rust", &buffer);
        let each = |spans: Vec<(usize, Color32)>| spans.into_iter().flat_map(|(n, c)| std::iter::repeat_n(c, n)).collect::<Vec<_>>();
        let raw = each(doc.line_spans(1, lines[1], "scheme", &theme).expect("colours"));
        let from = lines[1].find("r#").expect("r#");
        let to = lines[1].rfind('#').expect("#");
        assert!(raw[from..=to].iter().all(|c| *c == raw[from]), "{raw:?}");
        assert_ne!(raw[from], raw[4], "a string isn't coloured as `let`");
        // `add` is a field name and a method called: the method pattern comes later and wins.
        let call = each(doc.line_spans(2, lines[2], "scheme", &theme).expect("colours"));
        let main = each(doc.line_spans(0, lines[0], "scheme", &theme).expect("colours"));
        assert_eq!(call[12], main[3], "a method call is coloured as a function");
    }

    #[test]
    fn a_big_file_is_parsed_on_another_thread_and_its_lines_wait_for_it() {
        let text = "fn f() { let x = 1; }\n".repeat(5000);
        let buffer = buffer_of(&text);
        let mut doc = DocTree::default();
        assert_eq!(doc.update("Rust", &buffer), Update::Same);
        assert!(doc.is_parsing());
        let theme = syntect::highlighting::Theme::default();
        assert!(doc.line_spans(0, "fn f() { let x = 1; }", "test", &theme).is_none(), "no colours before the tree");
        let began = Instant::now();
        while doc.update("Rust", &buffer) != Update::NewTree {
            assert!(began.elapsed() < Duration::from_secs(30), "the parse came back");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(doc.is_active() && !doc.is_parsing());
        assert!(doc.line_spans(0, "fn f() { let x = 1; }", "test", &theme).is_some());
    }

    #[test]
    fn a_language_without_a_tree_is_left_to_the_grammar() {
        let buffer = buffer_of("10 PRINT \"HELLO\"");
        let mut doc = DocTree::default();
        assert_eq!(doc.update("BBC BASIC", &buffer), Update::Same);
        assert!(!doc.is_active());
    }
}
