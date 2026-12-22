//! Subtrees: the nodes of a syntax tree as the parser builds them, shared between trees and parse-stack versions.
//! Follows the C runtime's `subtree.c`. The C version packs small leaves into the pointer itself; here every
//! subtree is an `Arc`, which behaves the same (an inline leaf is never fragile, never has external tokens and
//! has no error cost, as a heap one in the same position).

use std::sync::Arc;

use super::language::Language;
use super::{
    Length, StateId, Symbol, ERROR_COST_PER_MISSING_TREE, ERROR_COST_PER_RECOVERY, ERROR_COST_PER_SKIPPED_CHAR,
    ERROR_COST_PER_SKIPPED_LINE, ERROR_COST_PER_SKIPPED_TREE, InputEdit, SYM_END, SYM_ERROR, SYM_ERROR_REPEAT,
    TREE_STATE_NONE,
};

#[derive(Clone, Default)]
pub struct SubtreeData {
    pub padding: Length,
    pub size: Length,
    pub lookahead_bytes: u32,
    pub error_cost: u32,
    pub symbol: Symbol,
    pub parse_state: StateId,
    pub visible: bool,
    pub named: bool,
    pub extra: bool,
    pub fragile_left: bool,
    pub fragile_right: bool,
    pub has_changes: bool,
    pub has_external_tokens: bool,
    pub has_external_scanner_state_change: bool,
    pub depends_on_column: bool,
    pub is_missing: bool,
    pub is_keyword: bool,
    pub children: Vec<Subtree>,
    // For parent nodes.
    pub visible_child_count: u32,
    pub named_child_count: u32,
    pub visible_descendant_count: u32,
    pub dynamic_precedence: i32,
    pub repeat_depth: u32,
    pub production_id: u16,
    pub first_leaf_symbol: Symbol,
    pub first_leaf_parse_state: StateId,
    // For leaves made by an external scanner: the scanner's state after it.
    pub external_scanner_state: Vec<u8>,
    // For error leaves: the first character that couldn't be read.
    pub lookahead_char: i32,
}

impl Drop for SubtreeData {
    /// Frees a deep tree without recursing once per level.
    fn drop(&mut self) {
        let mut stack = std::mem::take(&mut self.children);
        while let Some(child) = stack.pop() {
            if let Ok(mut data) = Arc::try_unwrap(child.0) {
                stack.append(&mut data.children);
            }
        }
    }
}

#[derive(Clone)]
pub struct Subtree(pub(crate) Arc<SubtreeData>);

impl std::fmt::Debug for Subtree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Subtree(symbol {}, {} children)", self.0.symbol, self.0.children.len())
    }
}

fn error_extent_cost(size: Length) -> u32 {
    ERROR_COST_PER_RECOVERY
        + ERROR_COST_PER_SKIPPED_CHAR * size.bytes
        + ERROR_COST_PER_SKIPPED_LINE * size.extent.row
}

impl Subtree {
    pub fn data(&self) -> &SubtreeData {
        &self.0
    }

    /// The subtree's data to change, copying it first if anything else shares it.
    pub fn make_mut(&mut self) -> &mut SubtreeData {
        Arc::make_mut(&mut self.0)
    }

    pub fn is_unique(&self) -> bool {
        Arc::strong_count(&self.0) == 1
    }

    pub fn ptr_eq(&self, other: &Subtree) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    fn placeholder() -> Subtree {
        Subtree(Arc::new(SubtreeData::default()))
    }

    pub fn symbol(&self) -> Symbol {
        self.0.symbol
    }
    pub fn visible(&self) -> bool {
        self.0.visible
    }
    pub fn named(&self) -> bool {
        self.0.named
    }
    pub fn extra(&self) -> bool {
        self.0.extra
    }
    pub fn has_changes(&self) -> bool {
        self.0.has_changes
    }
    pub fn missing(&self) -> bool {
        self.0.is_missing
    }
    pub fn is_keyword(&self) -> bool {
        self.0.is_keyword
    }
    pub fn parse_state(&self) -> StateId {
        self.0.parse_state
    }
    pub fn lookahead_bytes(&self) -> u32 {
        self.0.lookahead_bytes
    }
    pub fn padding(&self) -> Length {
        self.0.padding
    }
    pub fn size(&self) -> Length {
        self.0.size
    }
    pub fn total_size(&self) -> Length {
        self.0.padding.add(self.0.size)
    }
    pub fn total_bytes(&self) -> u32 {
        self.total_size().bytes
    }
    pub fn child_count(&self) -> usize {
        self.0.children.len()
    }
    pub fn children(&self) -> &[Subtree] {
        &self.0.children
    }
    pub fn repeat_depth(&self) -> u32 {
        if self.0.children.is_empty() {
            0
        } else {
            self.0.repeat_depth
        }
    }
    pub fn is_repetition(&self) -> bool {
        !self.0.named && !self.0.visible && !self.0.children.is_empty()
    }
    pub fn visible_descendant_count(&self) -> u32 {
        if self.0.children.is_empty() {
            0
        } else {
            self.0.visible_descendant_count
        }
    }
    pub fn visible_child_count(&self) -> u32 {
        if self.0.children.is_empty() {
            0
        } else {
            self.0.visible_child_count
        }
    }
    pub fn named_child_count(&self) -> u32 {
        if self.0.children.is_empty() {
            0
        } else {
            self.0.named_child_count
        }
    }
    pub fn error_cost(&self) -> u32 {
        if self.0.is_missing {
            ERROR_COST_PER_MISSING_TREE + ERROR_COST_PER_RECOVERY
        } else {
            self.0.error_cost
        }
    }
    pub fn dynamic_precedence(&self) -> i32 {
        if self.0.children.is_empty() {
            0
        } else {
            self.0.dynamic_precedence
        }
    }
    pub fn production_id(&self) -> u16 {
        if self.0.children.is_empty() {
            0
        } else {
            self.0.production_id
        }
    }
    pub fn fragile_left(&self) -> bool {
        self.0.fragile_left
    }
    pub fn fragile_right(&self) -> bool {
        self.0.fragile_right
    }
    pub fn has_external_tokens(&self) -> bool {
        self.0.has_external_tokens
    }
    pub fn has_external_scanner_state_change(&self) -> bool {
        self.0.has_external_scanner_state_change
    }
    pub fn depends_on_column(&self) -> bool {
        self.0.depends_on_column
    }
    pub fn is_fragile(&self) -> bool {
        self.0.fragile_left || self.0.fragile_right
    }
    pub fn is_error(&self) -> bool {
        self.0.symbol == SYM_ERROR
    }
    pub fn is_eof(&self) -> bool {
        self.0.symbol == SYM_END
    }
    pub fn leaf_symbol(&self) -> Symbol {
        if self.0.children.is_empty() {
            self.0.symbol
        } else {
            self.0.first_leaf_symbol
        }
    }
    pub fn leaf_parse_state(&self) -> StateId {
        if self.0.children.is_empty() {
            self.0.parse_state
        } else {
            self.0.first_leaf_parse_state
        }
    }

    /// The external scanner state stored on a leaf made by the scanner (empty for anything else).
    pub fn external_scanner_state(&self) -> &[u8] {
        if self.0.has_external_tokens && self.0.children.is_empty() {
            &self.0.external_scanner_state
        } else {
            &[]
        }
    }

    pub fn set_extra(&mut self, extra: bool) {
        self.make_mut().extra = extra;
    }

    pub fn set_symbol(&mut self, symbol: Symbol, language: &Language) {
        let md = language.symbol_metadata(symbol);
        let data = self.make_mut();
        data.symbol = symbol;
        data.named = md.named;
        data.visible = md.visible;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_leaf(
        symbol: Symbol,
        padding: Length,
        size: Length,
        lookahead_bytes: u32,
        parse_state: StateId,
        has_external_tokens: bool,
        depends_on_column: bool,
        is_keyword: bool,
        is_missing: bool,
        language: &Language,
    ) -> Subtree {
        let md = language.symbol_metadata(symbol);
        let mut data = SubtreeData::default();
        data.padding = padding;
        data.size = size;
        data.lookahead_bytes = lookahead_bytes;
        data.symbol = symbol;
        data.parse_state = parse_state;
        data.visible = md.visible;
        data.named = md.named;
        data.extra = symbol == SYM_END;
        data.fragile_left = is_missing;
        data.fragile_right = is_missing;
        data.has_external_tokens = has_external_tokens;
        data.depends_on_column = depends_on_column;
        data.is_missing = is_missing;
        data.is_keyword = is_keyword;
        Subtree(Arc::new(data))
    }

    pub fn new_error(
        lookahead_char: i32,
        padding: Length,
        size: Length,
        bytes_scanned: u32,
        parse_state: StateId,
        language: &Language,
    ) -> Subtree {
        let mut result =
            Subtree::new_leaf(SYM_ERROR, padding, size, bytes_scanned, parse_state, false, false, false, false, language);
        let data = result.make_mut();
        data.fragile_left = true;
        data.fragile_right = true;
        data.lookahead_char = lookahead_char;
        result
    }

    pub fn new_missing_leaf(
        symbol: Symbol,
        state: StateId,
        padding: Length,
        lookahead_bytes: u32,
        language: &Language,
    ) -> Subtree {
        Subtree::new_leaf(symbol, padding, Length::ZERO, lookahead_bytes, state, false, false, false, true, language)
    }

    /// A parent node with these children.
    pub fn new_node(symbol: Symbol, children: Vec<Subtree>, production_id: u16, language: &Language) -> Subtree {
        let md = language.symbol_metadata(symbol);
        let fragile = symbol == SYM_ERROR || symbol == SYM_ERROR_REPEAT;
        let mut data = SubtreeData::default();
        data.symbol = symbol;
        data.visible = md.visible;
        data.named = md.named;
        data.fragile_left = fragile;
        data.fragile_right = fragile;
        data.production_id = production_id;
        data.children = children;
        summarize_children(&mut data, language);
        Subtree(Arc::new(data))
    }

    pub fn new_error_node(children: Vec<Subtree>, extra: bool, language: &Language) -> Subtree {
        let mut result = Subtree::new_node(SYM_ERROR, children, 0, language);
        result.make_mut().extra = extra;
        result
    }

    /// Orders two trees by symbol and shape, as the C `ts_subtree_compare`.
    pub fn compare(left: &Subtree, right: &Subtree) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        let mut stack = vec![(left.clone(), right.clone())];
        while let Some((l, r)) = stack.pop() {
            let ord = l.symbol().cmp(&r.symbol()).then(l.child_count().cmp(&r.child_count()));
            if ord != Ordering::Equal {
                return ord;
            }
            for i in (0..l.child_count()).rev() {
                stack.push((l.children()[i].clone(), r.children()[i].clone()));
            }
        }
        Ordering::Equal
    }

    pub fn last_external_token(&self) -> Option<Subtree> {
        if !self.has_external_tokens() {
            return None;
        }
        let mut tree = self.clone();
        while tree.child_count() > 0 {
            let mut next = None;
            for child in tree.children().iter().rev() {
                if child.has_external_tokens() {
                    next = Some(child.clone());
                    break;
                }
            }
            match next {
                Some(n) => tree = n,
                None => break,
            }
        }
        Some(tree)
    }

    /// Applies an edit to the tree, shifting and resizing the nodes it touches and marking them changed, as the C
    /// `ts_subtree_edit`.
    pub fn edit(&mut self, input_edit: &InputEdit) {
        let edit = Edit {
            start: Length::new(input_edit.start_byte, input_edit.start_point),
            old_end: Length::new(input_edit.old_end_byte, input_edit.old_end_point),
            new_end: Length::new(input_edit.new_end_byte, input_edit.new_end_point),
        };
        edit_subtree(self, edit);
    }

    /// Writes the tree as an S-expression, as `ts_node_string` (named nodes only, with field names).
    pub fn to_sexp(&self, alias_symbol: Symbol, alias_is_named: bool, language: &Language) -> String {
        let mut out = String::new();
        write_sexp(self, &mut out, language, alias_symbol, alias_is_named, None, true);
        out
    }
}

#[derive(Clone, Copy)]
struct Edit {
    start: Length,
    old_end: Length,
    new_end: Length,
}

fn edit_subtree(tree: &mut Subtree, mut edit: Edit) {
    let is_noop = edit.old_end.bytes == edit.start.bytes && edit.new_end.bytes == edit.start.bytes;
    let is_pure_insertion = edit.old_end.bytes == edit.start.bytes;
    let parent_depends_on_column = tree.depends_on_column();
    let column_shifted = edit.new_end.extent.column != edit.old_end.extent.column;
    let mut size = tree.size();
    let mut padding = tree.padding();
    let total_size = padding.add(size);
    let lookahead_bytes = tree.lookahead_bytes();
    let end_byte = total_size.bytes + lookahead_bytes;
    if edit.start.bytes > end_byte || (is_noop && edit.start.bytes == end_byte) {
        return;
    }
    if edit.old_end.bytes <= padding.bytes {
        padding = edit.new_end.add(padding.sub(edit.old_end));
    } else if edit.start.bytes < padding.bytes {
        size = size.saturating_sub(edit.old_end.sub(padding));
        padding = edit.new_end;
    } else if edit.start.bytes < total_size.bytes || (edit.start.bytes == total_size.bytes && is_pure_insertion) {
        size = edit.new_end.sub(padding).add(total_size.saturating_sub(edit.old_end));
    }
    let data = tree.make_mut();
    data.padding = padding;
    data.size = size;
    data.has_changes = true;
    let children = &mut data.children;
    let mut child_right = Length::ZERO;
    for (i, child) in children.iter_mut().enumerate() {
        let child_size = child.total_size();
        let child_left = child_right;
        child_right = child_left.add(child_size);
        if child_right.bytes + child.lookahead_bytes() < edit.start.bytes {
            continue;
        }
        if ((child_left.bytes > edit.old_end.bytes)
            || (child_left.bytes == edit.old_end.bytes && child_size.bytes > 0 && i > 0))
            && (!parent_depends_on_column || child_left.extent.row > padding.extent.row)
            && (!child.depends_on_column() || !column_shifted || child_left.extent.row > edit.old_end.extent.row)
        {
            break;
        }
        let mut child_edit = Edit {
            start: edit.start.saturating_sub(child_left),
            old_end: edit.old_end.saturating_sub(child_left),
            new_end: edit.new_end.saturating_sub(child_left),
        };
        if child_right.bytes > edit.start.bytes || (child_right.bytes == edit.start.bytes && is_pure_insertion) {
            edit.new_end = edit.start;
        } else {
            child_edit.old_end = child_edit.start;
            child_edit.new_end = child_edit.start;
        }
        edit_subtree(child, child_edit);
    }
}

/// Works out everything about a parent node that depends on its children, as the C
/// `ts_subtree_summarize_children`.
pub fn summarize_children(data: &mut SubtreeData, language: &Language) {
    data.named_child_count = 0;
    data.visible_child_count = 0;
    data.error_cost = 0;
    data.repeat_depth = 0;
    data.visible_descendant_count = 0;
    data.has_external_tokens = false;
    data.depends_on_column = false;
    data.has_external_scanner_state_change = false;
    data.dynamic_precedence = 0;
    let mut structural_index = 0usize;
    let alias_sequence = language.alias_sequence(data.production_id);
    let mut lookahead_end_byte = 0u32;
    let child_count = data.children.len();
    for i in 0..child_count {
        let child = &data.children[i];
        if (i == 0 || data.size.extent.row == 0) && child.depends_on_column() {
            data.depends_on_column = true;
        }
        if child.has_external_scanner_state_change() {
            data.has_external_scanner_state_change = true;
        }
        if i == 0 {
            data.padding = child.padding();
            data.size = child.size();
        } else {
            data.size = data.size.add(child.total_size());
        }
        let child_lookahead_end_byte = data.padding.bytes + data.size.bytes + child.lookahead_bytes();
        if child_lookahead_end_byte > lookahead_end_byte {
            lookahead_end_byte = child_lookahead_end_byte;
        }
        let grandchild_count = child.child_count();
        if child.symbol() == SYM_ERROR_REPEAT {
            let extent_cost = error_extent_cost(child.size());
            data.error_cost += child.error_cost().saturating_sub(extent_cost);
        } else {
            data.error_cost += child.error_cost();
            if (data.symbol == SYM_ERROR || data.symbol == SYM_ERROR_REPEAT) && !child.extra() {
                if child.visible() {
                    data.error_cost += ERROR_COST_PER_SKIPPED_TREE;
                } else if grandchild_count > 0 {
                    data.error_cost += ERROR_COST_PER_SKIPPED_TREE * child.0.visible_child_count;
                }
            }
        }
        data.dynamic_precedence += child.dynamic_precedence();
        data.visible_descendant_count += child.visible_descendant_count();
        let alias = alias_sequence.and_then(|s| s.get(structural_index).copied()).unwrap_or(0);
        if !child.extra() && child.symbol() != 0 && alias != 0 {
            data.visible_descendant_count += 1;
            data.visible_child_count += 1;
            if language.symbol_metadata(alias).named {
                data.named_child_count += 1;
            }
        } else if child.visible() {
            data.visible_descendant_count += 1;
            data.visible_child_count += 1;
            if child.named() {
                data.named_child_count += 1;
            }
        } else if grandchild_count > 0 {
            data.visible_child_count += child.0.visible_child_count;
            data.named_child_count += child.0.named_child_count;
        }
        if child.has_external_tokens() {
            data.has_external_tokens = true;
        }
        if child.is_error() {
            data.fragile_left = true;
            data.fragile_right = true;
            data.parse_state = TREE_STATE_NONE;
        }
        if !child.extra() {
            structural_index += 1;
        }
    }
    data.lookahead_bytes = lookahead_end_byte.wrapping_sub(data.size.bytes).wrapping_sub(data.padding.bytes);
    if data.symbol == SYM_ERROR || data.symbol == SYM_ERROR_REPEAT {
        data.error_cost += error_extent_cost(data.size);
    }
    if child_count > 0 {
        let first_child = &data.children[0];
        let last_child = &data.children[child_count - 1];
        data.first_leaf_symbol = first_child.leaf_symbol();
        data.first_leaf_parse_state = first_child.leaf_parse_state();
        if first_child.fragile_left() {
            data.fragile_left = true;
        }
        if last_child.fragile_right() {
            data.fragile_right = true;
        }
        if child_count >= 2 && !data.visible && !data.named && first_child.symbol() == data.symbol {
            let d1 = first_child.repeat_depth();
            let d2 = last_child.repeat_depth();
            data.repeat_depth = if d1 > d2 { d1 + 1 } else { d2 + 1 };
        }
    }
}

/// Takes a subtree's data out of its `Arc` when nothing else shares it.
fn take_data(slot: &mut Subtree, placeholder: &Subtree) -> SubtreeData {
    let taken = std::mem::replace(slot, placeholder.clone());
    match Arc::try_unwrap(taken.0) {
        Ok(data) => data,
        Err(shared) => (*shared).clone(),
    }
}

/// Rotates a left-leaning run of a repetition so its depth halves, as the C `ts_subtree_compress`.
pub fn compress(tree: &mut Subtree, count: u32, language: &Language) {
    if !tree.is_unique() {
        return;
    }
    let placeholder = Subtree::placeholder();
    let symbol = tree.symbol();
    let mut current = take_data(tree, &placeholder);
    let mut path: Vec<SubtreeData> = Vec::new();
    let mut pending: Vec<SubtreeData> = Vec::new();
    for _ in 0..count {
        if current.children.len() < 2 {
            break;
        }
        let child = &current.children[0];
        if child.child_count() < 2 || !child.is_unique() || child.symbol() != symbol {
            break;
        }
        let grandchild = &child.children()[0];
        if grandchild.child_count() < 2 || !grandchild.is_unique() || grandchild.symbol() != symbol {
            break;
        }
        let mut child = take_data(&mut current.children[0], &placeholder);
        let mut grandchild = take_data(&mut child.children[0], &placeholder);
        let last = grandchild.children.len() - 1;
        child.children[0] = std::mem::replace(&mut grandchild.children[last], placeholder.clone());
        path.push(current);
        pending.push(child);
        current = grandchild;
    }
    // Put the rotated nodes back together from the bottom, summarising each as the C version does.
    let mut grandchild_holder = current;
    while let Some(mut parent) = path.pop() {
        let mut child = pending.pop().expect("one child per rotation");
        summarize_children(&mut child, language);
        let last = grandchild_holder.children.len() - 1;
        grandchild_holder.children[last] = Subtree(Arc::new(child));
        summarize_children(&mut grandchild_holder, language);
        parent.children[0] = Subtree(Arc::new(grandchild_holder));
        summarize_children(&mut parent, language);
        grandchild_holder = parent;
    }
    *tree = Subtree(Arc::new(grandchild_holder));
}

/// Balances the repetitions in a finished tree so long lists aren't deep chains, as the C
/// `ts_parser__balance_subtree`.
pub fn balance(tree: &mut Subtree, language: &Language) {
    balance_node(tree, language);
}

fn balance_node(tree: &mut Subtree, language: &Language) {
    if tree.child_count() == 0 || !tree.is_unique() {
        return;
    }
    if tree.0.repeat_depth > 0 {
        let depth1 = tree.children()[0].repeat_depth();
        let depth2 = tree.children()[tree.child_count() - 1].repeat_depth();
        if depth1 > depth2 {
            let mut i = (depth1 - depth2) / 2;
            while i > 0 {
                compress(tree, i, language);
                i /= 2;
            }
        }
    }
    if let Some(data) = Arc::get_mut(&mut tree.0) {
        for child in data.children.iter_mut() {
            balance_node(child, language);
        }
    }
}

fn write_char(out: &mut String, c: i32) {
    use std::fmt::Write;
    match c {
        -1 => out.push_str("INVALID"),
        0 => out.push_str("'\\0'"),
        10 => out.push_str("'\\n'"),
        9 => out.push_str("'\\t'"),
        13 => out.push_str("'\\r'"),
        32..=126 => {
            let _ = write!(out, "'{}'", c as u8 as char);
        }
        _ => {
            let _ = write!(out, "{c}");
        }
    }
}

fn write_sexp(
    tree: &Subtree,
    out: &mut String,
    language: &Language,
    alias_symbol: Symbol,
    alias_is_named: bool,
    field_name: Option<&str>,
    is_root: bool,
) {
    let is_visible =
        tree.missing() || if alias_symbol != 0 { alias_is_named } else { tree.visible() && tree.named() };
    if is_visible {
        if !is_root {
            out.push(' ');
            if let Some(f) = field_name {
                out.push_str(f);
                out.push_str(": ");
            }
        }
        if tree.is_error() && tree.child_count() == 0 && tree.size().bytes > 0 {
            out.push_str("(UNEXPECTED ");
            write_char(out, tree.0.lookahead_char);
        } else {
            let symbol = if alias_symbol != 0 { alias_symbol } else { tree.symbol() };
            let name = language.symbol_name(symbol);
            if tree.missing() {
                out.push_str("(MISSING ");
                if alias_is_named || tree.named() {
                    out.push_str(name);
                } else {
                    out.push('"');
                    out.push_str(name);
                    out.push('"');
                }
            } else {
                out.push('(');
                out.push_str(name);
            }
        }
    } else if is_root {
        let symbol = if alias_symbol != 0 { alias_symbol } else { tree.symbol() };
        let name = language.symbol_name(symbol);
        if tree.child_count() > 0 {
            out.push('(');
            out.push_str(name);
        } else if tree.named() {
            out.push('(');
            out.push_str(name);
            out.push(')');
        } else {
            out.push_str("(\"");
            out.push_str(name);
            out.push_str("\")");
        }
    }
    if tree.child_count() > 0 {
        let alias_sequence = language.alias_sequence(tree.0.production_id);
        let field_map = language.field_map(tree.0.production_id);
        let mut structural_child_index = 0usize;
        for child in tree.children() {
            if child.extra() {
                write_sexp(child, out, language, 0, false, None, false);
            } else {
                let child_alias = alias_sequence.and_then(|s| s.get(structural_child_index).copied()).unwrap_or(0);
                let child_alias_named = child_alias != 0 && language.symbol_metadata(child_alias).named;
                let mut child_field = if is_visible { None } else { field_name };
                for entry in field_map {
                    if !entry.inherited && entry.child_index as usize == structural_child_index {
                        child_field = language.field_name(entry.field_id);
                        break;
                    }
                }
                write_sexp(child, out, language, child_alias, child_alias_named, child_field, false);
                structural_child_index += 1;
            }
        }
    }
    if is_visible {
        out.push(')');
    }
}
