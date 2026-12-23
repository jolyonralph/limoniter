//! Languages inside other languages ("injections"): the HTML around a PHP file's `<?php ?>` blocks, the
//! JavaScript in an HTML `<script>`, the CSS in a `<style>`. A grammar's `injections.scm` captures the nodes whose
//! text is another language (`@injection.content`) and says which (`#set! injection.language`, or a captured
//! `@injection.language` node whose text names it). Each such stretch is parsed with its own grammar, and the
//! stretches can hold injections of their own.
//!
//! The C library parses an injection by giving the parser "included ranges" to read and jumping over the rest.
//! This port does the same thing more simply: the ranges' text is joined into one text and parsed whole, and each
//! node's place in the joined text is mapped back to the document through the list of ranges. A pattern marked
//! `injection.combined` (PHP's HTML, split up by the PHP blocks) joins all its matches into one layer; otherwise
//! each match is a layer of its own. Each layer keeps its tree, so after an edit it's reparsed incrementally: the
//! old joined text is compared with the new one and the tree told of the difference, as with the document's own.

use std::ops::Range;
use std::sync::Arc;

use super::{languages, InputEdit, Language, Parser, Query, Tree};

/// Nested injections go no deeper than this (PHP holding HTML holding a script is three).
const MOST_DEPTH: usize = 4;
/// A document with more injected stretches than this has only the first ones parsed.
const MOST_LAYERS: usize = 1000;

/// One language's part of a document: the ranges of the document it covers, their text joined, and its tree.
#[derive(Clone)]
pub struct Layer {
    pub language: &'static str,
    /// The document's bytes this layer is made of, in order and not overlapping.
    pub ranges: Vec<Range<usize>>,
    /// The ranges' text, joined.
    pub text: Arc<Vec<u8>>,
    pub tree: Tree,
    /// 1 for an injection into the document's own language, 2 for one inside that, and so on.
    pub depth: usize,
    /// What the layer is, to find its old tree after an edit: the layer it's in, the pattern that made it and
    /// which match of that pattern it was (0 for a combined one).
    key: (usize, usize, usize),
}

impl Layer {
    /// Where a stretch of the joined text is in the document, as one or more ranges.
    pub fn to_document(&self, joined: Range<usize>) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        let mut at = 0;
        for range in &self.ranges {
            let len = range.end - range.start;
            let (from, to) = (joined.start.max(at), joined.end.min(at + len));
            if from < to {
                out.push(range.start + from - at..range.start + to - at);
            }
            at += len;
            if at >= joined.end {
                break;
            }
        }
        out
    }

    /// The stretch of the joined text a stretch of the document covers (what of it falls in the layer).
    pub fn to_joined(&self, document: Range<usize>) -> Range<usize> {
        let mut at = 0;
        let (mut start, mut end) = (None, 0);
        for range in &self.ranges {
            let len = range.end - range.start;
            let (from, to) = (document.start.max(range.start), document.end.min(range.end));
            if from < to {
                start.get_or_insert(at + from - range.start);
                end = at + to - range.start;
            }
            at += len;
        }
        start.map_or(0..0, |start| start..end.max(start))
    }
}

/// The grammar an injection's language name means, if Limoniter has one (names are matched without regard to
/// case, and the usual short names are known: `js`, `ts`, `sh`…).
pub fn language_named(name: &str) -> Option<&'static str> {
    let lower = name.trim().to_ascii_lowercase();
    let name = match lower.as_str() {
        "js" | "jsx" | "javascript" | "ecmascript" | "node" => "javascript",
        "ts" | "typescript" => "typescript",
        "tsx" => "tsx",
        "html" | "htm" | "xhtml" => "html",
        "css" => "css",
        "php" => "php",
        "json" => "json",
        "py" | "python" => "python",
        "rs" | "rust" => "rust",
        "c" | "h" => "c",
        "cpp" | "c++" | "cc" | "hpp" => "cpp",
        "go" | "golang" => "go",
        "java" => "java",
        "sh" | "bash" | "shell" => "bash",
        _ => return None,
    };
    languages::all().iter().find(|g| g.name == name).map(|g| g.name)
}

fn parse(language: &'static Language, text: &[u8], old: Option<(&Layer, &[u8])>) -> Option<Tree> {
    let mut parser = Parser::new();
    parser.set_language(language);
    let mut old_tree = None;
    if let Some((layer, new_text)) = old {
        let mut tree = layer.tree.clone();
        if let Some(edit) = edit_between(&layer.text, new_text) {
            tree.edit(&edit);
        } else {
            // The same text: the old tree is right as it stands.
            return Some(tree);
        }
        old_tree = Some(tree);
    }
    parser.parse(text, old_tree.as_ref())
}

/// The change from one text to another, as one edit (whatever is the same at the start and end is kept).
pub fn edit_between(old: &[u8], new: &[u8]) -> Option<InputEdit> {
    if old == new {
        return None;
    }
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let most_suffix = old.len().min(new.len()) - prefix;
    let suffix = old.iter().rev().zip(new.iter().rev()).take(most_suffix).take_while(|(a, b)| a == b).count();
    Some(InputEdit::from_texts(old, new, prefix, old.len() - suffix, new.len() - suffix))
}

/// A stretch of a layer one injection pattern found, in that layer's joined text.
struct Found {
    language: &'static str,
    ranges: Vec<Range<usize>>,
    pattern: usize,
    combined: bool,
}

/// The node's range, less its children's unless the pattern includes them (`injection.include-children`), as the
/// C library's highlighter does.
fn content_ranges(node: super::node::Node<'_>, include_children: bool) -> Vec<Range<usize>> {
    if include_children {
        return vec![node.byte_range()];
    }
    let mut out = Vec::new();
    let mut at = node.start_byte();
    for child in node.children() {
        if child.start_byte() > at {
            out.push(at..child.start_byte());
        }
        at = at.max(child.end_byte());
    }
    if node.end_byte() > at {
        out.push(at..node.end_byte());
    }
    out
}

/// What a layer's injection query finds in it.
fn find(query: &Query, tree: &Tree, text: &[u8]) -> Vec<Found> {
    let names = query.capture_names();
    let mut out = Vec::new();
    for m in query.matches(tree.root_node(), text, 0..text.len()) {
        let mut language = query.property(m.pattern_index, "injection.language").map(str::to_string);
        let mut contents = Vec::new();
        for capture in &m.captures {
            match names[capture.index as usize].as_str() {
                "injection.language" => language = Some(capture.node.utf8_text(text).to_string()),
                "injection.content" => contents.push(capture.node),
                _ => {}
            }
        }
        let Some(language) = language.as_deref().and_then(language_named) else { continue };
        let include_children = query.has_property(m.pattern_index, "injection.include-children");
        let mut ranges: Vec<Range<usize>> =
            contents.into_iter().flat_map(|node| content_ranges(node, include_children)).filter(|r| r.start < r.end).collect();
        if ranges.is_empty() {
            continue;
        }
        ranges.sort_by_key(|r| r.start);
        let combined = query.has_property(m.pattern_index, "injection.combined");
        out.push(Found { language, ranges, pattern: m.pattern_index, combined });
    }
    out
}

/// Every layer injected into a document (not the document's own language), parsed, the deepest after the ones
/// they're in. `old` is the list from before the last edit, whose trees are reused; `injections` gives a
/// language's injection query.
pub fn layers(
    language: &'static str,
    tree: &Tree,
    text: &Arc<Vec<u8>>,
    old: &[Layer],
    injections: &dyn Fn(&'static str) -> Option<Arc<Query>>,
) -> Vec<Layer> {
    let mut out: Vec<Layer> = Vec::new();
    // Layers still to look inside: the index in `out` (None for the document itself), with its language, tree,
    // text and ranges.
    let whole: Vec<Range<usize>> = std::iter::once(0..text.len()).collect();
    let mut queue: Vec<(Option<usize>, &'static str, Tree, Arc<Vec<u8>>, Vec<Range<usize>>, usize)> =
        vec![(None, language, tree.clone(), text.clone(), whole, 0)];
    let mut next = 0;
    while next < queue.len() {
        let (parent, parent_language, parent_tree, parent_text, parent_ranges, depth) = queue[next].clone();
        next += 1;
        if depth >= MOST_DEPTH {
            continue;
        }
        let Some(query) = injections(parent_language) else { continue };
        let parent_key = parent.map_or(0, |p| p + 1);
        let parent_layer = Layer {
            language: parent_language,
            ranges: parent_ranges,
            text: parent_text.clone(),
            tree: parent_tree.clone(),
            depth,
            key: (0, 0, 0),
        };
        // Combined patterns' matches are gathered into one layer each (per language); the rest stay apart.
        let mut grouped: Vec<Found> = Vec::new();
        for found in find(&query, &parent_tree, &parent_text) {
            if found.combined
                && let Some(group) = grouped.iter_mut().find(|g| g.combined && g.pattern == found.pattern && g.language == found.language)
            {
                group.ranges.extend(found.ranges);
                continue;
            }
            grouped.push(found);
        }
        let mut ordinal = 0;
        for found in grouped {
            if out.len() >= MOST_LAYERS {
                break;
            }
            let Some(grammar) = languages::get(found.language) else { continue };
            let mut ranges: Vec<Range<usize>> = found.ranges.into_iter().flat_map(|r| parent_layer.to_document(r)).collect();
            ranges.sort_by_key(|r| r.start);
            // Join touching ranges, and drop any overlap.
            let mut merged: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
            for r in ranges {
                match merged.last_mut() {
                    Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
                    _ => merged.push(r),
                }
            }
            let mut joined = Vec::with_capacity(merged.iter().map(|r| r.end - r.start).sum());
            for r in &merged {
                joined.extend_from_slice(&text[r.clone()]);
            }
            let key = (parent_key, found.pattern, if found.combined { 0 } else { ordinal + 1 });
            if !found.combined {
                ordinal += 1;
            }
            let reused = old.iter().find(|l| l.key == key && l.language == found.language);
            let Some(layer_tree) = parse(grammar, &joined, reused.map(|l| (l, joined.as_slice()))) else { continue };
            let joined = Arc::new(joined);
            out.push(Layer {
                language: found.language,
                ranges: merged.clone(),
                text: joined.clone(),
                tree: layer_tree.clone(),
                depth: depth + 1,
                key,
            });
            queue.push((Some(out.len() - 1), found.language, layer_tree, joined, merged, depth + 1));
        }
    }
    out
}
