//! Syntax trees and their nodes. Follows the C runtime's `tree.c` and `node.c`: a node is a subtree with its
//! position and the alias its parent gives it; hidden subtrees (repetitions, rules whose names start with `_`) are
//! looked through, so the nodes seen are the grammar's visible ones.

use super::language::Language;
use super::subtree::Subtree;
use super::{FieldId, InputEdit, Length, Point, Symbol, SYM_ERROR};

/// A parsed syntax tree.
#[derive(Clone)]
pub struct Tree {
    pub root: Subtree,
    pub language: &'static Language,
}

impl std::fmt::Debug for Tree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Tree({})", self.root_node().to_sexp())
    }
}

impl Tree {
    pub fn root_node(&self) -> Node<'_> {
        Node { tree: self, subtree: &self.root, position: self.root.padding(), alias: 0 }
    }

    /// Tells the tree about an edit to its text, so the next parse can reuse what the edit didn't touch.
    pub fn edit(&mut self, edit: &InputEdit) {
        self.root.edit(edit);
    }

    /// How much memory the tree's nodes take, roughly, in bytes (shared nodes are counted once per tree).
    pub fn memory_size(&self) -> usize {
        let mut total = 0;
        let mut stack = vec![&self.root];
        // A shared subtree (a leaf used in several places) is stored once, so it's counted once.
        let mut seen = std::collections::HashSet::new();
        while let Some(st) = stack.pop() {
            if !seen.insert(std::sync::Arc::as_ptr(&st.0)) {
                continue;
            }
            total += std::mem::size_of::<super::subtree::SubtreeData>()
                + 16
                + std::mem::size_of_val(st.children())
                + st.data().external_scanner_state.len();
            stack.extend(st.children());
        }
        total
    }
}

/// A node in a syntax tree.
#[derive(Clone, Copy)]
pub struct Node<'a> {
    pub tree: &'a Tree,
    pub(crate) subtree: &'a Subtree,
    position: Length,
    alias: Symbol,
}

impl PartialEq for Node<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.subtree, other.subtree) && self.position.bytes == other.position.bytes
    }
}

impl std::fmt::Debug for Node<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{{Node {} {:?} - {:?}}}", self.kind(), self.start_position(), self.end_position())
    }
}

struct ChildIterator<'a> {
    tree: &'a Tree,
    parent: &'a Subtree,
    position: Length,
    child_index: usize,
    structural_child_index: usize,
    alias_sequence: Option<&'a [Symbol]>,
}

impl<'a> ChildIterator<'a> {
    fn done(&self) -> bool {
        self.child_index == self.parent.child_count()
    }

    fn next_node(&mut self) -> Option<Node<'a>> {
        if self.done() {
            return None;
        }
        let child = &self.parent.children()[self.child_index];
        let mut alias = 0;
        if !child.extra() {
            if let Some(seq) = self.alias_sequence {
                alias = seq.get(self.structural_child_index).copied().unwrap_or(0);
            }
            self.structural_child_index += 1;
        }
        if self.child_index > 0 {
            self.position = self.position.add(child.padding());
        }
        let node = Node { tree: self.tree, subtree: child, position: self.position, alias };
        self.position = self.position.add(child.size());
        self.child_index += 1;
        Some(node)
    }
}

impl<'a> Node<'a> {
    fn language(&self) -> &'static Language {
        self.tree.language
    }

    fn iterate_children(&self) -> ChildIterator<'a> {
        ChildIterator {
            tree: self.tree,
            parent: self.subtree,
            position: self.position,
            child_index: 0,
            structural_child_index: 0,
            alias_sequence: if self.subtree.child_count() > 0 {
                self.language().alias_sequence(self.subtree.data().production_id)
            } else {
                None
            },
        }
    }

    fn is_relevant(&self, include_anonymous: bool) -> bool {
        if include_anonymous {
            self.subtree.visible() || self.alias != 0
        } else if self.alias != 0 {
            self.language().symbol_metadata(self.alias).named
        } else {
            self.subtree.visible() && self.subtree.named()
        }
    }

    fn relevant_child_count(&self, include_anonymous: bool) -> u32 {
        if include_anonymous {
            self.subtree.visible_child_count()
        } else {
            self.subtree.named_child_count()
        }
    }

    /// An identity for the node, the same for the same node within one tree.
    pub fn id(&self) -> usize {
        self.subtree as *const Subtree as usize
    }

    pub fn start_byte(&self) -> usize {
        self.position.bytes as usize
    }

    pub fn end_byte(&self) -> usize {
        (self.position.bytes + self.subtree.size().bytes) as usize
    }

    pub fn byte_range(&self) -> std::ops::Range<usize> {
        self.start_byte()..self.end_byte()
    }

    pub fn start_position(&self) -> Point {
        self.position.extent
    }

    pub fn end_position(&self) -> Point {
        self.position.extent.add(self.subtree.size().extent)
    }

    /// The node's symbol, as the grammar's public symbol (aliases applied).
    pub fn kind_id(&self) -> Symbol {
        let symbol = if self.alias != 0 { self.alias } else { self.subtree.symbol() };
        self.language().public_symbol(symbol)
    }

    /// The node's type name, as written in queries.
    pub fn kind(&self) -> &'static str {
        let symbol = if self.alias != 0 { self.alias } else { self.subtree.symbol() };
        self.language().symbol_name(symbol)
    }

    pub fn grammar_id(&self) -> Symbol {
        self.subtree.symbol()
    }

    pub fn is_named(&self) -> bool {
        if self.alias != 0 {
            self.language().symbol_metadata(self.alias).named
        } else {
            self.subtree.named()
        }
    }

    pub fn is_extra(&self) -> bool {
        self.subtree.extra()
    }

    pub fn is_missing(&self) -> bool {
        self.subtree.missing()
    }

    pub fn is_error(&self) -> bool {
        self.kind_id() == SYM_ERROR
    }

    pub fn has_error(&self) -> bool {
        self.is_error() || self.subtree.error_cost() > 0
    }

    pub fn has_changes(&self) -> bool {
        self.subtree.has_changes()
    }

    pub fn child_count(&self) -> usize {
        self.subtree.visible_child_count() as usize
    }

    pub fn named_child_count(&self) -> usize {
        self.subtree.named_child_count() as usize
    }

    fn child_inner(&self, mut child_index: u32, include_anonymous: bool) -> Option<Node<'a>> {
        let mut result = *self;
        let mut did_descend = true;
        while did_descend {
            did_descend = false;
            let mut index = 0;
            let mut iterator = result.iterate_children();
            while let Some(child) = iterator.next_node() {
                if child.is_relevant(include_anonymous) {
                    if index == child_index {
                        return Some(child);
                    }
                    index += 1;
                } else {
                    let grandchild_index = child_index - index;
                    let grandchild_count = child.relevant_child_count(include_anonymous);
                    if grandchild_index < grandchild_count {
                        did_descend = true;
                        result = child;
                        child_index = grandchild_index;
                        break;
                    }
                    index += grandchild_count;
                }
            }
        }
        None
    }

    pub fn child(&self, index: usize) -> Option<Node<'a>> {
        self.child_inner(index as u32, true)
    }

    pub fn named_child(&self, index: usize) -> Option<Node<'a>> {
        self.child_inner(index as u32, false)
    }

    /// The node's visible children, in order.
    pub fn children(&self) -> Vec<Node<'a>> {
        let mut out = Vec::new();
        self.collect_children(true, &mut out);
        out
    }

    pub fn named_children(&self) -> Vec<Node<'a>> {
        let mut out = Vec::new();
        self.collect_children(false, &mut out);
        out
    }

    fn collect_children(&self, include_anonymous: bool, out: &mut Vec<Node<'a>>) {
        let mut iterator = self.iterate_children();
        while let Some(child) = iterator.next_node() {
            if child.is_relevant(include_anonymous) {
                out.push(child);
            } else if child.relevant_child_count(include_anonymous) > 0 {
                child.collect_children(include_anonymous, out);
            }
        }
    }

    /// The node's visible children with the field name each has in this node, as a tree cursor gives them.
    pub fn children_with_fields(&self) -> Vec<(Node<'a>, Option<&'static str>)> {
        let mut out = Vec::new();
        self.collect_with_fields(None, &mut out);
        out
    }

    fn collect_with_fields(&self, inherited: Option<&'static str>, out: &mut Vec<(Node<'a>, Option<&'static str>)>) {
        let lang = self.language();
        let field_map = if self.subtree.child_count() > 0 { lang.field_map(self.subtree.data().production_id) } else { &[] };
        let mut iterator = self.iterate_children();
        loop {
            let structural_index = iterator.structural_child_index;
            let Some(child) = iterator.next_node() else { break };
            let mut field = None;
            if !child.is_extra() {
                for entry in field_map {
                    if !entry.inherited && entry.child_index as usize == structural_index {
                        field = lang.field_name(entry.field_id);
                        break;
                    }
                }
            }
            let field = if child.is_extra() { None } else { field.or(inherited) };
            if child.is_relevant(true) {
                out.push((child, field));
            } else if child.relevant_child_count(true) > 0 {
                child.collect_with_fields(field, out);
            }
        }
    }

    pub fn parent(&self) -> Option<Node<'a>> {
        let mut node = self.tree.root_node();
        if std::ptr::eq(node.subtree, self.subtree) {
            return None;
        }
        loop {
            match node.child_with_descendant(self) {
                Some(next) if !std::ptr::eq(next.subtree, self.subtree) => node = next,
                _ => break,
            }
        }
        Some(node)
    }

    /// The child of this node that contains `descendant` (or is it).
    pub fn child_with_descendant(&self, descendant: &Node<'a>) -> Option<Node<'a>> {
        let start_byte = descendant.start_byte();
        let end_byte = descendant.end_byte();
        let is_empty = start_byte == end_byte;
        let mut current = *self;
        loop {
            let mut iter = current.iterate_children();
            loop {
                let child = iter.next_node()?;
                if child.start_byte() > start_byte {
                    return None;
                }
                current = child;
                if std::ptr::eq(current.subtree, descendant.subtree) {
                    return Some(current);
                }
                if is_empty
                    && iter.position.bytes as usize >= end_byte
                    && current.child_count() > 0
                    && let Some(found) = current.child_with_descendant(descendant)
                {
                    return Some(if current.is_relevant(true) { current } else { found });
                }
                let keep_going = if is_empty {
                    (iter.position.bytes as usize) <= end_byte
                } else {
                    (iter.position.bytes as usize) < end_byte
                };
                if !(keep_going || current.child_count() == 0) {
                    break;
                }
            }
            if current.is_relevant(true) {
                return Some(current);
            }
        }
    }

    pub fn child_by_field_id(&self, field_id: FieldId) -> Option<Node<'a>> {
        let mut node = *self;
        'recur: loop {
            if field_id == 0 || node.child_count() == 0 {
                return None;
            }
            let lang = node.language();
            let map = lang.field_map(node.subtree.data().production_id);
            let mut start = 0;
            let mut end = map.len();
            if start == end {
                return None;
            }
            while map[start].field_id < field_id {
                start += 1;
                if start == end {
                    return None;
                }
            }
            while map[end - 1].field_id > field_id {
                end -= 1;
                if start == end {
                    return None;
                }
            }
            let mut iterator = node.iterate_children();
            while let Some(child) = iterator.next_node() {
                if !child.subtree.extra() {
                    let index = iterator.structural_child_index - 1;
                    if index < map[start].child_index as usize {
                        continue;
                    }
                    if map[start].inherited {
                        if start + 1 == end {
                            node = child;
                            continue 'recur;
                        } else {
                            if let Some(result) = child.child_by_field_id(field_id) {
                                return Some(result);
                            }
                            start += 1;
                            if start == end {
                                return None;
                            }
                        }
                    } else if child.is_relevant(true) {
                        return Some(child);
                    } else if child.child_count() > 0 {
                        return child.child(0);
                    } else {
                        start += 1;
                        if start == end {
                            return None;
                        }
                    }
                }
            }
            return None;
        }
    }

    pub fn child_by_field_name(&self, name: &str) -> Option<Node<'a>> {
        self.child_by_field_id(self.language().field_id_for_name(name))
    }

    fn next_sibling_inner(&self, include_anonymous: bool) -> Option<Node<'a>> {
        let target_end_byte = self.end_byte();
        let mut node = self.parent();
        let mut later_node: Option<Node<'a>> = None;
        let mut later_node_is_relevant = false;
        while let Some(n) = node {
            let mut later_child: Option<Node<'a>> = None;
            let mut later_child_is_relevant = false;
            let mut child_containing_target: Option<Node<'a>> = None;
            let mut iterator = n.iterate_children();
            while let Some(child) = iterator.next_node() {
                if iterator.position.bytes as usize <= target_end_byte {
                    continue;
                }
                let start_byte = self.start_byte();
                let child_start_byte = child.start_byte();
                let is_empty = start_byte == target_end_byte;
                let contains_target =
                    if is_empty { child_start_byte < start_byte } else { child_start_byte <= start_byte };
                if contains_target {
                    if !std::ptr::eq(child.subtree, self.subtree) {
                        child_containing_target = Some(child);
                    }
                } else if child.is_relevant(include_anonymous) {
                    later_child = Some(child);
                    later_child_is_relevant = true;
                    break;
                } else if child.relevant_child_count(include_anonymous) > 0 {
                    later_child = Some(child);
                    later_child_is_relevant = false;
                    break;
                }
            }
            if let Some(c) = child_containing_target {
                if later_child.is_some() {
                    later_node = later_child;
                    later_node_is_relevant = later_child_is_relevant;
                }
                node = Some(c);
            } else if later_child_is_relevant {
                return later_child;
            } else if later_child.is_some() {
                node = later_child;
            } else if later_node_is_relevant {
                return later_node;
            } else {
                node = later_node;
            }
        }
        None
    }

    pub fn next_sibling(&self) -> Option<Node<'a>> {
        self.next_sibling_inner(true)
    }

    pub fn next_named_sibling(&self) -> Option<Node<'a>> {
        self.next_sibling_inner(false)
    }

    pub fn prev_sibling(&self) -> Option<Node<'a>> {
        let parent = self.parent()?;
        let siblings = parent.children();
        let index = siblings.iter().position(|s| s == self)?;
        index.checked_sub(1).map(|i| siblings[i])
    }

    pub fn prev_named_sibling(&self) -> Option<Node<'a>> {
        let parent = self.parent()?;
        let siblings = parent.children();
        let index = siblings.iter().position(|s| s == self)?;
        siblings[..index].iter().rev().find(|s| s.is_named()).copied()
    }

    fn descendant_for_byte_range_inner(&self, range_start: usize, range_end: usize, include_anonymous: bool) -> Option<Node<'a>> {
        if range_start > range_end {
            return None;
        }
        let mut node = *self;
        let mut last_visible_node = *self;
        let mut did_descend = true;
        while did_descend {
            did_descend = false;
            let mut iterator = node.iterate_children();
            while let Some(child) = iterator.next_node() {
                let node_end = iterator.position.bytes as usize;
                if node_end < range_end {
                    continue;
                }
                let is_empty = child.start_byte() == node_end;
                if if is_empty { node_end < range_start } else { node_end <= range_start } {
                    continue;
                }
                if range_start < child.start_byte() {
                    break;
                }
                node = child;
                if node.is_relevant(include_anonymous) {
                    last_visible_node = node;
                }
                did_descend = true;
                break;
            }
        }
        Some(last_visible_node)
    }

    /// The smallest node that spans the byte range.
    pub fn descendant_for_byte_range(&self, start: usize, end: usize) -> Option<Node<'a>> {
        self.descendant_for_byte_range_inner(start, end, true)
    }

    /// The smallest named node that spans the byte range.
    pub fn named_descendant_for_byte_range(&self, start: usize, end: usize) -> Option<Node<'a>> {
        self.descendant_for_byte_range_inner(start, end, false)
    }

    /// The node as an S-expression, as the C `ts_node_string`.
    pub fn to_sexp(self) -> String {
        let lang = self.language();
        let alias_visible = self.alias != 0 && lang.symbol_metadata(self.alias).visible;
        self.subtree.to_sexp(self.alias, alias_visible, lang)
    }

    /// The text of the node in `source`.
    pub fn utf8_text<'s>(&self, source: &'s [u8]) -> &'s str {
        source.get(self.byte_range()).and_then(|b| std::str::from_utf8(b).ok()).unwrap_or("")
    }
}
