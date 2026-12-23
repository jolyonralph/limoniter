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

use crate::semantic_theme::{capture_as_token, SemanticRules};
use crate::text_buffer::TextBuffer;
use crate::treesitter::injection::{self, Layer};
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
        "HTML" => "html",
        "CSS" => "css",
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
                ("php", "injections") => Some(include_str!("../data/treesitter/queries/php-injections.scm")),
                ("html", "injections") => Some(include_str!("../data/treesitter/queries/html-injections.scm")),
                ("javascript", "injections") => Some(include_str!("../data/treesitter/queries/javascript-injections.scm")),
                _ => None,
            }
        };
    }
    queries!("json", "rust", "c", "cpp", "python", "javascript", "typescript", "tsx", "go", "java", "bash", "php", "html", "css")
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

/// The colour a theme gives each capture of a query (None: plain text). Where the theme has semantic colours
/// (VS Code's `semanticTokenColors`), a capture takes the one its kind of token would; otherwise, or when they say
/// nothing about it, the colour of the scope it stands for in the syntax colour scheme.
fn capture_colours(query: &Query, theme: &Theme, rules: Option<&SemanticRules>) -> Vec<Option<Color32>> {
    let highlighter = Highlighter::new(theme);
    query
        .capture_names()
        .iter()
        .map(|name| {
            if let Some(rules) = rules {
                let (kind, modifiers) = capture_as_token(name);
                if !kind.is_empty()
                    && let Some(colour) = rules.resolve(kind, modifiers).colour
                {
                    return Some(colour);
                }
            }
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

fn query_for(language: &'static str) -> Option<Arc<Query>> {
    query(language, "highlights")
}

/// Paints the colours of a highlight query's captures in `range` of a tree's text into `painted` (which starts at
/// byte `offset` of the document); `place` gives where a stretch of the tree's text is in the document. When
/// several patterns capture one node, the last in the query counts, as in Tree-sitter's own highlighter; an inner
/// node's colour goes over its outer one's.
#[allow(clippy::too_many_arguments)]
fn paint(
    query: &Query,
    tree: &Tree,
    text: &[u8],
    range: std::ops::Range<usize>,
    colours: &[Option<Color32>],
    painted: &mut [Option<Color32>],
    offset: usize,
    place: impl Fn(std::ops::Range<usize>) -> Vec<std::ops::Range<usize>>,
) {
    let captures: Vec<_> = query
        .captures(tree.root_node(), text, range)
        .into_iter()
        .filter(|(capture, _)| !query.capture_names()[capture.index as usize].starts_with('_'))
        .filter_map(|(capture, _)| Some((capture.node, colours.get(capture.index as usize).copied().flatten()?)))
        .collect();
    let mut final_colours: HashMap<usize, Color32> = HashMap::new();
    for (node, colour) in &captures {
        final_colours.insert(node.id(), *colour);
    }
    let end = offset + painted.len();
    for (node, _) in &captures {
        let Some(colour) = final_colours.remove(&node.id()) else { continue };
        for stretch in place(node.byte_range()) {
            let from = stretch.start.clamp(offset, end) - offset;
            let to = stretch.end.clamp(offset, end) - offset;
            painted[from..to].fill(Some(colour));
        }
    }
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
    layers: Vec<Layer>,
    took: Duration,
}

fn parse(language: &'static Language, text: &Text, old_tree: Option<Tree>) -> (Option<Tree>, Duration) {
    let began = Instant::now();
    let mut parser = Parser::new();
    parser.set_language(language);
    let tree = parser.parse(&text.bytes, old_tree.as_ref());
    (tree, began.elapsed())
}

/// Parses a document and the languages injected into it (HTML in PHP, scripts in HTML), reusing the old trees.
fn parse_with_layers(name: &'static str, language: &'static Language, text: &Text, old_tree: Option<Tree>, old_layers: &[Layer]) -> Parsed {
    let began = Instant::now();
    let (tree, _) = parse(language, text, old_tree);
    let layers = match &tree {
        Some(tree) => injection::layers(name, tree, &text.bytes, old_layers, &|language| query(language, "injections")),
        None => Vec::new(),
    };
    Parsed { version: 0, text: text.clone(), tree, layers, took: began.elapsed() }
}

/// One document's syntax tree, kept up to date with its text.
#[derive(Default)]
pub struct DocTree {
    language: Option<&'static str>,
    text: Text,
    tree: Option<Tree>,
    /// The languages inside the document's own (Tree-sitter injections), each with its tree.
    layers: Vec<Layer>,
    /// The buffer version the tree is for, and the one being parsed on another thread.
    version: u64,
    pending: Option<(u64, Receiver<Parsed>)>,
    /// While a parse is away, lines from here on have changed since the tree was made.
    stale_from: Option<usize>,
    last_took: Duration,
    /// Each line's colours as runs, worked out a chunk at a time; cleared with each new tree or colour scheme.
    spans: HashMap<usize, Vec<(usize, Color32)>>,
    /// The colour scheme's name, and the colour of each highlight capture for each language coloured so far.
    colours: Option<(String, HashMap<&'static str, Vec<Option<Color32>>>)>,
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
            let parsed = parse_with_layers(name, language, &text, old_tree, &self.layers);
            self.install(Parsed { version, ..parsed });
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
        let old_layers = self.layers.clone();
        std::thread::spawn(move || {
            let parsed = parse_with_layers(name, language, &text, old_tree, &old_layers);
            let _ = send.send(Parsed { version, ..parsed });
        });
        self.pending = Some((version, receive));
        update
    }

    fn install(&mut self, parsed: Parsed) {
        self.version = parsed.version;
        self.text = parsed.text;
        self.tree = parsed.tree;
        self.layers = parsed.layers;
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
            self.colours = Some((theme_name.to_string(), HashMap::new()));
            self.spans.clear();
        }
        if !self.spans.contains_key(&line) {
            self.colour_chunk(language, line - line % CHUNK_LINES, theme)?;
        }
        self.spans.get(&line).cloned()
    }

    /// The colour of each of a language's highlight captures in the scheme in use, worked out once per scheme.
    fn colours_for(&mut self, language: &'static str, theme: &Theme) -> Option<Vec<Option<Color32>>> {
        let (scheme, colours) = self.colours.as_mut()?;
        if let Some(found) = colours.get(language) {
            return Some(found.clone());
        }
        let rules = crate::vsix::semantic_rules(scheme);
        let found = capture_colours(&*query(language, "highlights")?, theme, rules.as_deref());
        colours.insert(language, found.clone());
        Some(found)
    }

    fn colour_chunk(&mut self, language: &'static str, first: usize, theme: &Theme) -> Option<()> {
        let query = query(language, "highlights")?;
        let colours = self.colours_for(language, theme)?;
        let tree = self.tree.as_ref()?;
        let plain = Highlighter::new(theme).get_default().foreground;
        let plain = Color32::from_rgb(plain.r, plain.g, plain.b);
        let last = (first + CHUNK_LINES).min(self.text.line_count());
        let start = self.text.line_starts.get(first).copied()?;
        let end = self.text.line_range(last.saturating_sub(1)).map_or(self.text.bytes.len(), |r| r.end);
        let mut painted: Vec<Option<Color32>> = vec![None; end - start];
        paint(&query, tree, &self.text.bytes, start..end, &colours, &mut painted, start, |r| std::iter::once(r).collect());
        // Then the languages inside it (HTML in PHP, then the scripts in that HTML), each over the one it's in.
        let layers = self.layers.clone();
        for layer in &layers {
            let joined = layer.to_joined(start..end);
            if joined.is_empty() {
                continue;
            }
            let (Some(layer_query), Some(layer_colours)) = (query_for(layer.language), self.colours_for(layer.language, theme)) else {
                continue;
            };
            paint(&layer_query, &layer.tree, &layer.text, joined, &layer_colours, &mut painted, start, |r| layer.to_document(r));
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
        for name in ["json", "rust", "c", "cpp", "python", "javascript", "typescript", "tsx", "go", "java", "bash", "php", "html", "css"] {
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

    /// Each character's colour on a line, from a document in a language.
    fn colours_of(syntax: &str, lines: &[&str], line: usize) -> Vec<Color32> {
        let engine = crate::highlight::load_now();
        let theme = engine.scheme(&crate::theme::syntax_scheme());
        let buffer = buffer_of(&lines.join("\n"));
        let mut doc = DocTree::default();
        doc.update(syntax, &buffer);
        let spans = doc.line_spans(line, lines[line], "scheme", &theme).expect("colours");
        spans.into_iter().flat_map(|(n, c)| std::iter::repeat_n(c, n)).collect()
    }

    const PAGE: [&str; 7] = [
        "<html>",
        "<head><style>body { color: red; }</style></head>",
        "<body>",
        "<?php echo \"hello\"; ?>",
        "<script>let total = add(1, 2);</script>",
        "</body>",
        "</html>",
    ];

    #[test]
    fn a_php_file_colours_its_html_and_the_script_and_style_inside() {
        let php: Vec<Vec<Color32>> = (0..PAGE.len()).map(|n| colours_of("PHP", &PAGE, n)).collect();
        let html: Vec<Vec<Color32>> = (0..PAGE.len()).map(|n| colours_of("HTML", &PAGE, n)).collect();
        // Outside the PHP block the page is coloured as HTML would be on its own, scripts and styles too.
        for n in [0, 1, 2, 4, 5, 6] {
            assert_eq!(php[n], html[n], "line {n}");
        }
        // The tag name isn't the plain colour of the brackets around it.
        assert_ne!(php[0][1], php[0][0]);
        // The script is coloured as JavaScript is.
        let script = "let total = add(1, 2);";
        let js = colours_of("JavaScript", &[script], 0);
        let at = PAGE[4].find("let").expect("let");
        assert_eq!(&php[4][at..at + script.len()], js.as_slice());
        assert_ne!(js[0], js[4], "`let` is a keyword, `total` isn't");
        // The style is coloured as CSS is.
        let style = "body { color: red; }";
        let css = colours_of("CSS", &[style], 0);
        let at = PAGE[1].find("body {").expect("style");
        assert_eq!(&php[1][at..at + style.len()], css.as_slice());
        // The PHP itself is still PHP's: `echo` a keyword, the string a string.
        let echo = colours_of("PHP", &["<?php echo \"hello\"; ?>"], 0);
        assert_eq!(php[3], echo);
    }

    #[test]
    fn an_edit_inside_a_script_is_reparsed_and_coloured_as_a_fresh_parse() {
        let engine = crate::highlight::load_now();
        let theme = engine.scheme(&crate::theme::syntax_scheme());
        let mut buffer = buffer_of(&PAGE.join("\n"));
        let mut doc = DocTree::default();
        doc.update("PHP", &buffer);
        // `let` becomes `const`, inside the script.
        let at = PAGE[4].find("let").expect("let");
        buffer.select_chars((4, at), (4, at + 3));
        buffer.insert_exact("const");
        assert_eq!(doc.update("PHP", &buffer), Update::NewTree);
        let edited: Vec<String> = buffer.all_lines().iter().map(|l| l.to_string()).collect();
        assert!(edited[4].contains("const total"));
        let script = doc.layers.iter().find(|l| l.language == "javascript").expect("a script layer");
        assert_eq!(script.text.as_slice(), b"const total = add(1, 2);");
        let mut fresh = DocTree::default();
        fresh.update("PHP", &buffer_of(&edited.join("\n")));
        assert_eq!(script.tree.root_node().to_sexp(), fresh.layers.iter().find(|l| l.language == "javascript").unwrap().tree.root_node().to_sexp());
        for (n, line) in edited.iter().enumerate() {
            assert_eq!(doc.line_spans(n, line, "scheme", &theme), fresh.line_spans(n, line, "scheme", &theme), "line {n}");
        }
    }

    #[test]
    fn php_text_is_one_html_layer_across_the_php_blocks() {
        let lines = ["<ul>", "<?php foreach ($items as $item): ?>", "  <li><?= $item ?></li>", "<?php endforeach; ?>", "</ul>"];
        let buffer = buffer_of(&lines.join("\n"));
        let mut doc = DocTree::default();
        doc.update("PHP", &buffer);
        let html: Vec<_> = doc.layers.iter().filter(|l| l.language == "html").collect();
        assert_eq!(html.len(), 1, "combined into one");
        assert!(html[0].ranges.len() >= 3);
        let sexp = html[0].tree.root_node().to_sexp();
        assert!(sexp.contains("(element (start_tag (tag_name))"), "{sexp}");
        assert!(!html[0].tree.root_node().has_error(), "{sexp}");
    }

    #[test]
    fn a_themes_semantic_colours_go_to_the_captures_they_name() {
        let engine = crate::highlight::load_now();
        let theme = engine.scheme(&crate::theme::syntax_scheme());
        let query = query("rust", "highlights").expect("a query");
        let red = Color32::from_rgb(0xff, 0, 0);
        let rules = SemanticRules::parse(serde_json::json!({ "function": "#ff0000" }).as_object().unwrap(), None, Color32::BLACK);
        let themed = capture_colours(&query, &theme, Some(&rules));
        let plain = capture_colours(&query, &theme, None);
        let names = query.capture_names();
        let at = |name: &str| names.iter().position(|n| n == name).expect(name);
        assert_eq!(themed[at("function")], Some(red), "@function takes the theme's function colour");
        assert_ne!(plain[at("function")], Some(red));
        // A capture the rules don't name keeps the colour of its scope.
        assert_eq!(themed[at("keyword")], plain[at("keyword")]);
    }
}
